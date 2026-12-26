//! A video doorbell has its services and reports a press to subscribers (#127).

use std::{collections::HashSet, io, sync::Arc};

use async_trait::async_trait;
use hap::{
    HapType,
    accessory::{
        AccessoryInformation, HapAccessory, ip_camera::Camera,
        video_doorbell::VideoDoorbellAccessory,
    },
    camera::{
        PreparedStream, SelectedStreamConfiguration, SetupEndpointsRequest, StreamHandler,
        SupportedAudioStreamConfiguration, SupportedVideoStreamConfiguration,
    },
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
    async fn snapshot(&self, _: u32, _: u32) -> io::Result<Vec<u8>> {
        Ok(vec![0xff, 0xd8])
    }
}

#[tokio::test]
async fn a_doorbell_has_unique_ids_one_primary_service_and_rings() {
    let video = SupportedVideoStreamConfiguration {
        profiles: vec![],
        levels: vec![],
        resolutions: vec![],
    };
    let audio = SupportedAudioStreamConfiguration {
        codecs: vec![],
        comfort_noise: false,
    };
    let mut doorbell = VideoDoorbellAccessory::new(
        1,
        AccessoryInformation::default(),
        Arc::new(Still),
        &video,
        &audio,
    )
    .await
    .unwrap();

    let mut ids = Vec::new();
    let mut primary = Vec::new();
    for service in doorbell.get_services() {
        ids.push(service.get_id());
        if service.get_primary() {
            primary.push(service.get_type());
        }
        ids.extend(service.get_characteristics().iter().map(|c| c.get_id()));
    }
    assert_eq!(
        ids.len(),
        ids.iter().collect::<HashSet<_>>().len(),
        "{ids:?}"
    );
    assert_eq!(primary, [HapType::Doorbell]);
    doorbell.ring().await.unwrap();
    // A second press is reported too, though the value is the same.
    doorbell.ring().await.unwrap();
}
