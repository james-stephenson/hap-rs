use std::{io, sync::Arc};

use async_trait::async_trait;
use futures::future::{BoxFuture, FutureExt};
use serde::ser::{Serialize, SerializeStruct, Serializer};

use crate::{
    HapType,
    accessory::{AccessoryInformation, HapAccessory},
    camera::{
        StreamHandler, StreamSessions, SupportedAudioStreamConfiguration,
        SupportedVideoStreamConfiguration,
    },
    service::{
        HapService, accessory_information::AccessoryInformationService,
        camera_stream_management::CameraStreamManagementService, microphone::MicrophoneService,
    },
};

/// What an application provides for an IP camera: still pictures and, as a [`StreamHandler`], live video.
///
/// Send each video frame as one H.264 slice. An iPhone did not accept key frames cut into several, and showed a still
/// picture until it gave up.
#[async_trait]
pub trait Camera: StreamHandler {
    /// Takes a JPEG picture of about the given size.
    async fn snapshot(&self, width: u32, height: u32) -> io::Result<Vec<u8>>;
}

/// IP Camera Accessory. Add it with the category [`IpCamera`](crate::accessory::AccessoryCategory::IpCamera).
pub struct IpCameraAccessory {
    /// ID of the IP Camera Accessory.
    id: u64,

    /// Accessory Information Service.
    pub accessory_information: AccessoryInformationService,
    /// Camera Stream Management Service.
    pub stream_management: CameraStreamManagementService,
    /// Microphone Service.
    pub microphone: MicrophoneService,

    camera: Arc<dyn Camera>,
    sessions: StreamSessions,
}

impl IpCameraAccessory {
    /// Creates a new IP Camera Accessory that offers the given video and audio.
    pub async fn new<C: Camera + 'static>(
        id: u64,
        information: AccessoryInformation,
        camera: Arc<C>,
        video: &SupportedVideoStreamConfiguration,
        audio: &SupportedAudioStreamConfiguration,
    ) -> io::Result<Self> {
        let accessory_information = information.to_service(1, id).map_err(io::Error::other)?;
        // The information service uses instance IDs up to 14.
        let mut stream_management = CameraStreamManagementService::new(16, id);
        stream_management.set_primary(true);
        let microphone = MicrophoneService::new(32, id);

        let sessions = StreamSessions::new(camera.clone());
        sessions
            .configure(&mut stream_management, video, audio)
            .await?;

        Ok(Self {
            id,
            accessory_information,
            stream_management,
            microphone,
            camera,
            sessions,
        })
    }
}

impl HapAccessory for IpCameraAccessory {
    fn get_id(&self) -> u64 {
        self.id
    }

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn get_service(&self, hap_type: HapType) -> Option<&dyn HapService> {
        self.get_services()
            .into_iter()
            .find(|service| service.get_type() == hap_type)
    }

    fn get_mut_service(&mut self, hap_type: HapType) -> Option<&mut dyn HapService> {
        self.get_mut_services()
            .into_iter()
            .find(|service| service.get_type() == hap_type)
    }

    fn get_services(&self) -> Vec<&dyn HapService> {
        vec![
            &self.accessory_information,
            &self.stream_management,
            &self.microphone,
        ]
    }

    fn get_mut_services(&mut self) -> Vec<&mut dyn HapService> {
        vec![
            &mut self.accessory_information,
            &mut self.stream_management,
            &mut self.microphone,
        ]
    }

    fn snapshot(
        &mut self,
        width: u32,
        height: u32,
    ) -> Option<BoxFuture<'static, io::Result<Vec<u8>>>> {
        let camera = self.camera.clone();
        Some(async move { camera.snapshot(width, height).await }.boxed())
    }

    fn written(&mut self, iid: u64, connection: u64) -> Option<BoxFuture<'_, io::Result<()>>> {
        Some(
            self.sessions
                .written(&mut self.stream_management, iid, connection)
                .boxed(),
        )
    }

    fn connection_ended(&mut self, connection: u64) -> Option<BoxFuture<'_, ()>> {
        Some(
            self.sessions
                .connection_ended(&mut self.stream_management, connection)
                .boxed(),
        )
    }
}

impl Serialize for IpCameraAccessory {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("HapAccessory", 2)?;
        state.serialize_field("aid", &self.get_id())?;
        state.serialize_field("services", &self.get_services())?;
        state.end()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::camera::{
        AudioCodec, PreparedStream, SampleRate, SelectedStreamConfiguration, SetupEndpointsRequest,
    };

    struct Still;

    #[async_trait]
    impl StreamHandler for Still {
        async fn prepare(&self, _: &SetupEndpointsRequest) -> io::Result<PreparedStream> {
            Err(io::Error::other("no video"))
        }

        async fn start(
            &self,
            _: &SetupEndpointsRequest,
            _: &SelectedStreamConfiguration,
        ) -> io::Result<()> {
            Ok(())
        }

        async fn reconfigure(&self, _: &SelectedStreamConfiguration) -> io::Result<()> {
            Ok(())
        }

        async fn stop(&self, _: [u8; 16]) {}
    }

    #[async_trait]
    impl Camera for Still {
        async fn snapshot(&self, width: u32, height: u32) -> io::Result<Vec<u8>> {
            Ok(format!("{width}x{height}").into_bytes())
        }
    }

    #[tokio::test]
    async fn the_camera_has_unique_instance_ids_and_takes_pictures() {
        let video = SupportedVideoStreamConfiguration {
            profiles: vec![],
            levels: vec![],
            resolutions: vec![],
        };
        let audio = SupportedAudioStreamConfiguration {
            codecs: vec![(AudioCodec::Opus, SampleRate::Khz24)],
            comfort_noise: false,
        };
        // Every optional field of the information, so that it uses all the IDs it can.
        let information = AccessoryInformation {
            firmware_revision: Some("1".into()),
            hardware_revision: Some("1".into()),
            software_revision: Some("1".into()),
            product_data: Some(vec![1]),
            accessory_flags: Some(0),
            application_matching_identifier: Some(vec![1]),
            configured_name: Some("Camera".into()),
            hardware_finish: Some(vec![1]),
            ..Default::default()
        };
        let mut camera = IpCameraAccessory::new(1, information, Arc::new(Still), &video, &audio)
            .await
            .unwrap();

        let mut ids = Vec::new();
        for service in camera.get_services() {
            ids.push(service.get_id());
            for characteristic in service.get_characteristics() {
                ids.push(characteristic.get_id());
            }
        }
        assert_eq!(
            ids.len(),
            ids.iter().collect::<HashSet<_>>().len(),
            "{ids:?}"
        );

        let picture = camera.snapshot(64, 48).unwrap().await.unwrap();
        assert_eq!(picture, b"64x48");
    }
}
