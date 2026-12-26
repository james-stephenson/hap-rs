//! The TLV8 values with which a controller and an IP camera agree on a live stream.
//!
//! A camera publishes what it can do as the supported video, audio and RTP configurations. A controller then writes a
//! [`SetupEndpointsRequest`] with its address and SRTP keys, reads back a [`SetupEndpointsResponse`], and starts,
//! changes and stops the stream by writing a [`SelectedStreamConfiguration`]. The application sends the media.
//!
//! The layout follows the work of Kacper Stasik in pull request 93 of the upstream project, which also provides the
//! bytes captured from an Apple controller that the tests use.

mod session;
pub(crate) mod tlv8;

pub use session::{PreparedStream, StreamHandler, StreamSessions};

use std::{fmt, net::IpAddr};

use tlv8::{Items, Writer};

/// Why a value could not be read.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the TLV8 data ends inside an item")]
    Truncated,
    #[error("TLV8 item {0} is missing")]
    Missing(u8),
    #[error("TLV8 item {0} has a wrong length or value")]
    Invalid(u8),
}

macro_rules! byte_enum {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant = $value),+
        }

        // Not every value is both read and written.
        #[allow(dead_code)]
        impl $name {
            fn from_byte(kind: u8, byte: u8) -> Result<Self, Error> {
                match byte {
                    $($value => Ok(Self::$variant),)+
                    _ => Err(Error::Invalid(kind)),
                }
            }

            fn read(items: &Items, kind: u8) -> Result<Option<Self>, Error> {
                items.byte(kind)?.map(|byte| Self::from_byte(kind, byte)).transpose()
            }
        }
    };
}

byte_enum!(
    /// An H.264 profile.
    VideoProfile { Baseline = 0, Main = 1, High = 2 }
);
byte_enum!(
    /// An H.264 level.
    VideoLevel { Level3_1 = 0, Level3_2 = 1, Level4_0 = 2 }
);
byte_enum!(
    /// An audio codec a controller can play.
    AudioCodec { Pcmu = 0, Pcma = 1, AacEld = 2, Opus = 3 }
);
byte_enum!(
    /// An audio sample rate.
    SampleRate { Khz8 = 0, Khz16 = 1, Khz24 = 2 }
);
byte_enum!(
    /// The SRTP crypto suite of a stream.
    CryptoSuite { AesCm128HmacSha1_80 = 0, AesCm256HmacSha1_80 = 1, Disabled = 2 }
);
byte_enum!(
    /// What a controller asks of a stream.
    StreamCommand { End = 0, Start = 1, Suspend = 2, Resume = 3, Reconfigure = 4 }
);
byte_enum!(
    /// The answer to a request to set up endpoints.
    SetupStatus { Success = 0, Busy = 1, Error = 2 }
);
byte_enum!(
    /// Whether a camera's stream service can take a stream.
    StreamingStatus { Available = 0, InUse = 1, Unavailable = 2 }
);

impl StreamingStatus {
    /// The value of the Streaming Status characteristic.
    pub fn encode(self) -> Vec<u8> {
        Writer::default().item(1, &[self as u8]).finish()
    }
}

/// A picture size and frame rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub width: u16,
    pub height: u16,
    pub frames_per_second: u8,
}

/// The H.264 video a camera offers.
#[derive(Clone, Debug)]
pub struct SupportedVideoStreamConfiguration {
    pub profiles: Vec<VideoProfile>,
    pub levels: Vec<VideoLevel>,
    pub resolutions: Vec<Resolution>,
}

impl SupportedVideoStreamConfiguration {
    /// The value of the Supported Video Stream Configuration characteristic.
    pub fn encode(&self) -> Vec<u8> {
        let parameters = Writer::default()
            .list(1, self.profiles.iter().map(|profile| [*profile as u8]))
            .list(2, self.levels.iter().map(|level| [*level as u8]))
            // Non-interleaved packetization, the only mode.
            .item(3, &[0])
            .finish();
        let attributes = self.resolutions.iter().map(|resolution| {
            Writer::default()
                .item(1, &resolution.width.to_le_bytes())
                .item(2, &resolution.height.to_le_bytes())
                .item(3, &[resolution.frames_per_second])
                .finish()
        });
        let codec = Writer::default()
            // H.264
            .item(1, &[0])
            .item(2, &parameters)
            .list(3, attributes)
            .finish();
        Writer::default().item(1, &codec).finish()
    }
}

/// The audio a camera offers.
#[derive(Clone, Debug)]
pub struct SupportedAudioStreamConfiguration {
    /// Each codec with the sample rate it is sent at.
    pub codecs: Vec<(AudioCodec, SampleRate)>,
    pub comfort_noise: bool,
}

impl SupportedAudioStreamConfiguration {
    /// The value of the Supported Audio Stream Configuration characteristic.
    pub fn encode(&self) -> Vec<u8> {
        let codecs = self.codecs.iter().map(|(codec, sample_rate)| {
            let parameters = Writer::default()
                // One channel, variable bit rate.
                .item(1, &[1])
                .item(2, &[0])
                .item(3, &[*sample_rate as u8])
                .finish();
            Writer::default()
                .item(1, &[*codec as u8])
                .item(2, &parameters)
                .finish()
        });
        Writer::default()
            .list(1, codecs)
            .item(2, &[u8::from(self.comfort_noise)])
            .finish()
    }
}

/// The value of the Supported RTP Configuration characteristic: the crypto suites a camera offers.
pub fn supported_rtp_configuration(suites: &[CryptoSuite]) -> Vec<u8> {
    Writer::default()
        .list(2, suites.iter().map(|suite| [*suite as u8]))
        .finish()
}

/// Where one end of a stream receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub address: IpAddr,
    pub video_port: u16,
    pub audio_port: u16,
}

impl Endpoint {
    fn decode(items: &Items) -> Result<Endpoint, Error> {
        let is_ipv6 = items.required_byte(1)? != 0;
        let address = std::str::from_utf8(items.required(2)?)
            .ok()
            .and_then(|text| text.parse::<IpAddr>().ok())
            .filter(|address| address.is_ipv6() == is_ipv6)
            .ok_or(Error::Invalid(2))?;
        Ok(Endpoint {
            address,
            video_port: items.u16(3)?.ok_or(Error::Missing(3))?,
            audio_port: items.u16(4)?.ok_or(Error::Missing(4))?,
        })
    }

    fn encode(&self) -> Vec<u8> {
        Writer::default()
            .item(1, &[u8::from(self.address.is_ipv6())])
            .item(2, self.address.to_string().as_bytes())
            .item(3, &self.video_port.to_le_bytes())
            .item(4, &self.audio_port.to_le_bytes())
            .finish()
    }
}

/// The SRTP suite, master key and master salt of one medium.
#[derive(Clone, PartialEq, Eq)]
pub struct SrtpParameters {
    pub suite: CryptoSuite,
    pub master_key: Vec<u8>,
    pub master_salt: Vec<u8>,
}

/// Leaves the key and salt out, so that they do not reach a log.
impl fmt::Debug for SrtpParameters {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("SrtpParameters")
            .field("suite", &self.suite)
            .finish_non_exhaustive()
    }
}

impl SrtpParameters {
    fn decode(items: &Items) -> Result<SrtpParameters, Error> {
        Ok(SrtpParameters {
            suite: CryptoSuite::from_byte(1, items.required_byte(1)?)?,
            master_key: items.required(2)?.to_vec(),
            master_salt: items.required(3)?.to_vec(),
        })
    }

    fn encode(&self) -> Vec<u8> {
        Writer::default()
            .item(1, &[self.suite as u8])
            .item(2, &self.master_key)
            .item(3, &self.master_salt)
            .finish()
    }
}

/// What a controller writes to Setup Endpoints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupEndpointsRequest {
    pub session_id: [u8; 16],
    /// Where the controller receives the stream.
    pub controller: Endpoint,
    pub video: SrtpParameters,
    pub audio: SrtpParameters,
}

impl SetupEndpointsRequest {
    pub fn decode(data: &[u8]) -> Result<SetupEndpointsRequest, Error> {
        let items = Items::decode(data)?;
        Ok(SetupEndpointsRequest {
            session_id: items.required_array(1)?,
            controller: Endpoint::decode(&items.nested(3)?)?,
            video: SrtpParameters::decode(&items.nested(4)?)?,
            audio: SrtpParameters::decode(&items.nested(5)?)?,
        })
    }
}

/// What a controller then reads from Setup Endpoints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupEndpointsResponse {
    pub session_id: [u8; 16],
    pub status: SetupStatus,
    /// Where the camera sends from and receives.
    pub accessory: Endpoint,
    pub video: SrtpParameters,
    pub audio: SrtpParameters,
    pub video_ssrc: u32,
    pub audio_ssrc: u32,
}

impl SetupEndpointsResponse {
    pub fn encode(&self) -> Vec<u8> {
        Writer::default()
            .item(1, &self.session_id)
            .item(2, &[self.status as u8])
            .item(3, &self.accessory.encode())
            .item(4, &self.video.encode())
            .item(5, &self.audio.encode())
            .item(6, &self.video_ssrc.to_le_bytes())
            .item(7, &self.audio_ssrc.to_le_bytes())
            .finish()
    }
}

/// The RTP settings a controller chooses for one medium. A reconfiguration carries only those that change.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RtpParameters {
    pub payload_type: Option<u8>,
    pub ssrc: Option<u32>,
    /// In kbit/s.
    pub max_bitrate: Option<u16>,
    /// In seconds.
    pub min_rtcp_interval: Option<f32>,
    pub max_mtu: Option<u16>,
    pub comfort_noise_payload_type: Option<u8>,
}

impl RtpParameters {
    fn decode(items: &Items) -> Result<RtpParameters, Error> {
        Ok(RtpParameters {
            payload_type: items.byte(1)?,
            ssrc: items.u32(2)?,
            max_bitrate: items.u16(3)?,
            min_rtcp_interval: items.array(4)?.map(f32::from_le_bytes),
            max_mtu: items.u16(5)?,
            comfort_noise_payload_type: items.byte(6)?,
        })
    }
}

/// The video a controller chooses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectedVideo {
    pub profile: Option<VideoProfile>,
    pub level: Option<VideoLevel>,
    pub resolution: Option<Resolution>,
    pub rtp: RtpParameters,
}

impl SelectedVideo {
    fn decode(items: &Items) -> Result<SelectedVideo, Error> {
        let mut video = SelectedVideo::default();
        if items.get(2).is_some() {
            let parameters = items.nested(2)?;
            video.profile = VideoProfile::read(&parameters, 1)?;
            video.level = VideoLevel::read(&parameters, 2)?;
        }
        if items.get(3).is_some() {
            let attributes = items.nested(3)?;
            video.resolution = Some(Resolution {
                width: attributes.u16(1)?.ok_or(Error::Missing(1))?,
                height: attributes.u16(2)?.ok_or(Error::Missing(2))?,
                frames_per_second: attributes.required_byte(3)?,
            });
        }
        if items.get(4).is_some() {
            video.rtp = RtpParameters::decode(&items.nested(4)?)?;
        }
        Ok(video)
    }
}

/// The audio a controller chooses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectedAudio {
    pub codec: Option<AudioCodec>,
    pub channels: Option<u8>,
    pub variable_bitrate: Option<bool>,
    pub sample_rate: Option<SampleRate>,
    /// In milliseconds.
    pub packet_time: Option<u8>,
    pub rtp: RtpParameters,
    pub comfort_noise: bool,
}

impl SelectedAudio {
    fn decode(items: &Items) -> Result<SelectedAudio, Error> {
        let mut audio = SelectedAudio {
            codec: AudioCodec::read(items, 1)?,
            comfort_noise: items.byte(4)?.is_some_and(|byte| byte != 0),
            ..Default::default()
        };
        if items.get(2).is_some() {
            let parameters = items.nested(2)?;
            audio.channels = parameters.byte(1)?;
            audio.variable_bitrate = parameters.byte(2)?.map(|mode| mode == 0);
            audio.sample_rate = SampleRate::read(&parameters, 3)?;
            audio.packet_time = parameters.byte(4)?;
        }
        if items.get(3).is_some() {
            audio.rtp = RtpParameters::decode(&items.nested(3)?)?;
        }
        Ok(audio)
    }
}

/// What a controller writes to Selected RTP Stream Configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectedStreamConfiguration {
    pub session_id: [u8; 16],
    pub command: StreamCommand,
    pub video: Option<SelectedVideo>,
    pub audio: Option<SelectedAudio>,
}

impl SelectedStreamConfiguration {
    pub fn decode(data: &[u8]) -> Result<SelectedStreamConfiguration, Error> {
        let items = Items::decode(data)?;
        let session = items.nested(1)?;
        let video = items.get(2).map(Items::decode).transpose()?;
        let audio = items.get(3).map(Items::decode).transpose()?;
        Ok(SelectedStreamConfiguration {
            session_id: session.required_array(1)?,
            command: StreamCommand::from_byte(2, session.required_byte(2)?)?,
            video: video.as_ref().map(SelectedVideo::decode).transpose()?,
            audio: audio.as_ref().map(SelectedAudio::decode).transpose()?,
        })
    }
}

#[cfg(test)]
mod tests;
