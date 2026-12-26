use std::{io, sync::Arc};

use futures::future::BoxFuture;
use serde::ser::{Serialize, SerializeStruct, Serializer};
use serde_json::json;

use crate::{
    HapType,
    accessory::{
        AccessoryInformation, HapAccessory,
        ip_camera::{Camera, IpCameraAccessory},
    },
    camera::{SupportedAudioStreamConfiguration, SupportedVideoStreamConfiguration},
    characteristic::HapCharacteristic,
    service::{HapService, doorbell::DoorbellService, speaker::SpeakerService},
};

/// Video Doorbell Accessory: an IP camera with a button. Add it with the category
/// [`VideoDoorbell`](crate::accessory::AccessoryCategory::VideoDoorbell).
pub struct VideoDoorbellAccessory {
    /// The camera part: information, stream management and microphone.
    pub camera: IpCameraAccessory,
    /// Speaker Service.
    pub speaker: SpeakerService,
    /// Doorbell Service, the primary one.
    pub doorbell: DoorbellService,
}

impl VideoDoorbellAccessory {
    /// Creates a new Video Doorbell Accessory that offers the given video and audio.
    pub async fn new<C: Camera + 'static>(
        id: u64,
        information: AccessoryInformation,
        camera: Arc<C>,
        video: &SupportedVideoStreamConfiguration,
        audio: &SupportedAudioStreamConfiguration,
    ) -> io::Result<Self> {
        let mut camera = IpCameraAccessory::new(id, information, camera, video, audio).await?;
        camera.stream_management.set_primary(false);
        // The camera's services use instance IDs below 48.
        let speaker = SpeakerService::new(48, id);
        let mut doorbell = DoorbellService::new(64, id);
        doorbell.set_primary(true);

        Ok(Self {
            camera,
            speaker,
            doorbell,
        })
    }

    /// Reports a press of the button to the controllers, which notify the people at home.
    pub async fn ring(&mut self) -> io::Result<()> {
        // 0 is a single press.
        HapCharacteristic::set_value(&mut self.doorbell.programmable_switch_event, json!(0))
            .await
            .map_err(io::Error::other)
    }
}

impl HapAccessory for VideoDoorbellAccessory {
    fn get_id(&self) -> u64 {
        self.camera.get_id()
    }

    fn set_id(&mut self, id: u64) {
        self.camera.set_id(id);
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
        let mut services = self.camera.get_services();
        services.push(&self.speaker);
        services.push(&self.doorbell);
        services
    }

    fn get_mut_services(&mut self) -> Vec<&mut dyn HapService> {
        let mut services = self.camera.get_mut_services();
        services.push(&mut self.speaker);
        services.push(&mut self.doorbell);
        services
    }

    fn snapshot(
        &mut self,
        width: u32,
        height: u32,
    ) -> Option<BoxFuture<'static, io::Result<Vec<u8>>>> {
        self.camera.snapshot(width, height)
    }

    fn written(&mut self, iid: u64, connection: u64) -> Option<BoxFuture<'_, io::Result<()>>> {
        self.camera.written(iid, connection)
    }

    fn connection_ended(&mut self, connection: u64) -> Option<BoxFuture<'_, ()>> {
        self.camera.connection_ended(connection)
    }
}

impl Serialize for VideoDoorbellAccessory {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("HapAccessory", 2)?;
        state.serialize_field("aid", &self.get_id())?;
        state.serialize_field("services", &self.get_services())?;
        state.end()
    }
}
