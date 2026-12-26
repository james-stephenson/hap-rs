//! A camera that shows a test picture, sent with `ffmpeg`, so that no camera hardware is needed.
//!
//! With `-- --doorbell` it is a video doorbell, which `kill -USR1 <its process ID>` rings.
//!
//! Install `ffmpeg` with H.264 support, run `cargo run --example ip_camera` and add the camera in the Home app with the
//! code 111-22-333. The video has no sound.

use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    process::Stdio,
    sync::Arc,
};

use async_trait::async_trait;
use base64::prelude::{BASE64_STANDARD, Engine};
use hap::{
    Config, MacAddress, Pin, Result,
    accessory::{
        AccessoryCategory, AccessoryInformation,
        ip_camera::{Camera, IpCameraAccessory},
        video_doorbell::VideoDoorbellAccessory,
    },
    camera::{
        AudioCodec, Endpoint, PreparedStream, Resolution, SampleRate, SelectedStreamConfiguration,
        SetupEndpointsRequest, StreamHandler, SupportedAudioStreamConfiguration,
        SupportedVideoStreamConfiguration, VideoLevel, VideoProfile,
    },
    futures::lock::Mutex,
    server::{IpServer, Server},
    storage::{FileStorage, Storage},
};
use tokio::process::{Child, Command};

/// The synchronization source of the video, as `ffmpeg` sends it.
const VIDEO_SSRC: u32 = 0x0001_0001;
const AUDIO_SSRC: u32 = 0x0001_0002;

struct Stream {
    /// The ports told to the controller, held so that what it sends there is not refused.
    _ports: [UdpSocket; 2],
    ffmpeg: Option<Child>,
}

#[derive(Default)]
struct TestPicture {
    streams: Mutex<HashMap<[u8; 16], Stream>>,
}

/// The address of this computer that reaches the controller.
fn local_address(controller: SocketAddr) -> io::Result<IpAddr> {
    let any = match controller {
        SocketAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        SocketAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let socket = UdpSocket::bind((any, 0))?;
    socket.connect(controller)?;
    Ok(socket.local_addr()?.ip())
}

fn ffmpeg() -> Command {
    let mut command = Command::new("ffmpeg");
    command
        .args(["-hide_banner", "-loglevel", "error"])
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

/// The arguments that send the test picture as the controller selected. They hold the stream's key: do not log them.
fn video_arguments(
    request: &SetupEndpointsRequest,
    selected: &SelectedStreamConfiguration,
) -> io::Result<Vec<String>> {
    let missing = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "the video selection is incomplete",
        )
    };
    let video = selected.video.ok_or_else(missing)?;
    let size = video.resolution.ok_or_else(missing)?;
    let payload_type = video.rtp.payload_type.ok_or_else(missing)?;
    let bitrate = video.rtp.max_bitrate.ok_or_else(missing)?;
    let profile = match video.profile {
        Some(VideoProfile::Main) => "main",
        Some(VideoProfile::High) => "high",
        _ => "baseline",
    };
    let level = match video.level {
        Some(VideoLevel::Level3_2) => "3.2",
        Some(VideoLevel::Level4_0) => "4.0",
        _ => "3.1",
    };
    // The controller expects its own key and salt, joined.
    let key = [
        request.video.master_key.as_slice(),
        &request.video.master_salt,
    ]
    .concat();
    let to = SocketAddr::new(request.controller.address, request.controller.video_port);
    let packet_size = video.rtp.max_mtu.unwrap_or(1316);

    let source = format!(
        "testsrc=size={}x{}:rate={}",
        size.width, size.height, size.frames_per_second
    );
    let arguments = [
        "-re",
        "-f",
        "lavfi",
        "-i",
        &source,
        "-an",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-preset",
        "ultrafast",
        "-tune",
        "zerolatency",
        // One slice per frame. `zerolatency` would cut each into a slice per processor core, and an iPhone then never
        // accepts a key frame.
        "-x264-params",
        "sliced-threads=0",
        "-profile:v",
        profile,
        "-level:v",
        level,
        "-b:v",
        &format!("{bitrate}k"),
        "-maxrate",
        &format!("{bitrate}k"),
        "-bufsize",
        &format!("{}k", u32::from(bitrate) * 2),
        // A key frame every two seconds.
        "-g",
        &(u32::from(size.frames_per_second) * 2).to_string(),
        "-payload_type",
        &payload_type.to_string(),
        "-ssrc",
        &VIDEO_SSRC.to_string(),
        "-f",
        "rtp",
        "-srtp_out_suite",
        "AES_CM_128_HMAC_SHA1_80",
        "-srtp_out_params",
        &BASE64_STANDARD.encode(key),
        &format!("srtp://{to}?rtcpport={}&pkt_size={packet_size}", to.port()),
    ];
    Ok(arguments
        .iter()
        .map(|argument| argument.to_string())
        .collect())
}

#[async_trait]
impl StreamHandler for TestPicture {
    async fn prepare(&self, request: &SetupEndpointsRequest) -> io::Result<PreparedStream> {
        ffmpeg()
            .arg("-version")
            .stdout(Stdio::null())
            .status()
            .await?;
        let controller = SocketAddr::new(request.controller.address, request.controller.video_port);
        let address = local_address(controller)?;
        let ports = [
            UdpSocket::bind((address, 0))?,
            UdpSocket::bind((address, 0))?,
        ];
        let accessory = Endpoint {
            address,
            video_port: ports[0].local_addr()?.port(),
            audio_port: ports[1].local_addr()?.port(),
        };
        self.streams.lock().await.insert(
            request.session_id,
            Stream {
                _ports: ports,
                ffmpeg: None,
            },
        );
        Ok(PreparedStream {
            accessory,
            video_ssrc: VIDEO_SSRC,
            audio_ssrc: AUDIO_SSRC,
        })
    }

    async fn start(
        &self,
        request: &SetupEndpointsRequest,
        selected: &SelectedStreamConfiguration,
    ) -> io::Result<()> {
        let child = ffmpeg()
            .args(video_arguments(request, selected)?)
            .stdout(Stdio::null())
            .spawn()?;
        if let Some(stream) = self.streams.lock().await.get_mut(&request.session_id) {
            stream.ffmpeg = Some(child);
            println!("streaming to {}", request.controller.address);
        }
        Ok(())
    }

    async fn reconfigure(&self, _: &SelectedStreamConfiguration) -> io::Result<()> {
        // The test picture keeps the settings it started with.
        Ok(())
    }

    async fn stop(&self, session_id: [u8; 16]) {
        let stream = self.streams.lock().await.remove(&session_id);
        if let Some(mut child) = stream.and_then(|stream| stream.ffmpeg) {
            if let Err(e) = child.kill().await {
                eprintln!("could not stop ffmpeg: {e}");
            }
            println!("stream stopped");
        }
    }
}

#[async_trait]
impl Camera for TestPicture {
    async fn snapshot(&self, width: u32, height: u32) -> io::Result<Vec<u8>> {
        let source = format!(
            "testsrc=size={}x{}",
            width.clamp(16, 4096),
            height.clamp(16, 4096)
        );
        let output = ffmpeg()
            .args(["-f", "lavfi", "-i", &source, "-frames:v", "1"])
            .args(["-c:v", "mjpeg", "-f", "image2pipe", "pipe:1"])
            .output()
            .await?;
        if !output.status.success() {
            return Err(io::Error::other("ffmpeg could not make a picture"));
        }
        Ok(output.stdout)
    }
}

/// Waits for Ctrl-C or, on Unix, a termination signal such as a service manager sends.
async fn told_to_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => tokio::select! {
                _ = tokio::signal::ctrl_c() => {},
                _ = terminate.recv() => {},
            },
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[tokio::main]
async fn main() -> Result<()> {
    std::env::set_var("RUST_LOG", "hap=debug");
    env_logger::init();

    if ffmpeg()
        .arg("-version")
        .stdout(Stdio::null())
        .status()
        .await
        .is_err()
    {
        eprintln!(
            "ffmpeg is not installed: the camera can be paired, but shows no picture or video"
        );
    }

    let video = SupportedVideoStreamConfiguration {
        profiles: vec![
            VideoProfile::Baseline,
            VideoProfile::Main,
            VideoProfile::High,
        ],
        levels: vec![
            VideoLevel::Level3_1,
            VideoLevel::Level3_2,
            VideoLevel::Level4_0,
        ],
        resolutions: [
            (1920, 1080, 30),
            (1280, 720, 30),
            (640, 360, 30),
            (480, 270, 30),
            (320, 240, 15),
            (320, 180, 30),
        ]
        .map(|(width, height, frames_per_second)| Resolution {
            width,
            height,
            frames_per_second,
        })
        .to_vec(),
    };
    // A camera has to offer audio, although this one sends none.
    let audio = SupportedAudioStreamConfiguration {
        codecs: vec![
            (AudioCodec::Opus, SampleRate::Khz24),
            (AudioCodec::AacEld, SampleRate::Khz16),
        ],
        comfort_noise: false,
    };

    let picture = Arc::new(TestPicture::default());
    // As a doorbell it is another device, with its own name, ID and saved state.
    let doorbell = std::env::args().any(|argument| argument == "--doorbell");
    let (name, category, id_end, data) = if doorbell {
        (
            "Acme Doorbell",
            AccessoryCategory::VideoDoorbell,
            62,
            "data/video_doorbell",
        )
    } else {
        (
            "Acme Camera",
            AccessoryCategory::IpCamera,
            61,
            "data/ip_camera",
        )
    };
    let information = AccessoryInformation {
        name: name.into(),
        ..Default::default()
    };

    let mut storage = FileStorage::new(data).await?;
    let config = match storage.load_config().await {
        Ok(mut config) => {
            config.redetermine_local_ip();
            storage.save_config(&config).await?;
            config
        }
        Err(_) => {
            let config = Config {
                pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3])?,
                name: name.into(),
                device_id: MacAddress::from([10, 20, 30, 40, 50, id_end]),
                category,
                ..Default::default()
            };
            storage.save_config(&config).await?;
            config
        }
    };

    let server = IpServer::new(config, storage).await?;
    if doorbell {
        let accessory =
            VideoDoorbellAccessory::new(1, information, picture.clone(), &video, &audio).await?;
        let accessory = server.add_accessory(accessory).await?;
        #[cfg(unix)]
        tokio::spawn(async move {
            use hap::{HapType, serde_json::json};
            use tokio::signal::unix::{SignalKind, signal};
            let Ok(mut pressed) = signal(SignalKind::user_defined1()) else {
                return;
            };
            while pressed.recv().await.is_some() {
                println!("ding dong");
                let mut accessory = accessory.lock().await;
                let button = accessory
                    .get_mut_service(HapType::Doorbell)
                    .and_then(|service| {
                        service.get_mut_characteristic(HapType::ProgrammableSwitchEvent)
                    });
                if let Some(button) = button {
                    if let Err(e) = button.set_value(json!(0)).await {
                        eprintln!("could not ring: {e}");
                    }
                }
            }
        });
    } else {
        let camera =
            IpCameraAccessory::new(1, information, picture.clone(), &video, &audio).await?;
        server.add_accessory(camera).await?;
    }

    // Being told to stop ends any stream before the program exits, so that no ffmpeg is left running.
    tokio::select! {
        result = server.run_handle() => result?,
        _ = told_to_stop() => {},
    }
    let sessions: Vec<_> = picture.streams.lock().await.keys().copied().collect();
    for session in sessions {
        picture.stop(session).await;
    }
    Ok(())
}
