use std::{io, path::PathBuf};

use base64::prelude::{BASE64_STANDARD, Engine};
use futures::{
    executor,
    future::{BoxFuture, FutureExt},
};
use serde::ser::{Serialize, SerializeStruct, Serializer};
use serde_json::json;

use crate::{
    HapType, Result,
    accessory::{AccessoryInformation, HapAccessory},
    camera::tlv8::Writer,
    characteristic::{CharacteristicCallbacks, Format, HapCharacteristic, wire_value},
    lighting::AdaptiveLighting,
    service::{
        HapService, accessory_information::AccessoryInformationService, lightbulb::LightbulbService,
    },
};

/// A lightbulb with a colour temperature that offers Adaptive Lighting. It needs a home hub, such as a HomePod or an
/// Apple TV. Pass [`adaptive_lighting`](Self::adaptive_lighting) to
/// [`run`](AdaptiveLighting::run) once the accessory is on the server.
#[derive(Debug)]
pub struct AdaptiveLightbulbAccessory {
    id: u64,

    /// Accessory Information Service.
    pub accessory_information: AccessoryInformationService,
    /// Lightbulb Service.
    pub lightbulb: LightbulbService,

    lighting: AdaptiveLighting,
}

impl AdaptiveLightbulbAccessory {
    /// Creates a new adaptive lightbulb accessory.
    pub fn new(id: u64, information: AccessoryInformation) -> Result<Self> {
        let accessory_information = information.to_service(1, id)?;
        let lightbulb_id = accessory_information.get_characteristics().len() as u64;
        let mut lightbulb = LightbulbService::new(1 + lightbulb_id + 1, id);
        lightbulb.set_primary(true);
        // Colour would have to follow the temperature.
        lightbulb.hue = None;
        lightbulb.saturation = None;

        let brightness = lightbulb.brightness.as_ref().map(|c| c.get_id());
        let temperature = lightbulb.color_temperature.as_ref().map(|c| c.get_id());
        // Each names a characteristic, and says that it can follow a schedule of brightness (1) or colour (2).
        let supported = [(brightness, 1u8), (temperature, 2)]
            .into_iter()
            .filter_map(|(iid, kind)| {
                // Instance IDs of one accessory's lightbulb fit in a byte.
                let item = Writer::default().item(1, &[iid? as u8]).item(2, &[kind]);
                Some(item.finish())
            });
        let value = Writer::default().list(1, supported).finish();
        if let Some(c) = lightbulb
            .supported_characteristic_value_transition_configuration
            .as_mut()
        {
            executor::block_on(HapCharacteristic::publish_value(c, json!(value)))?;
        }

        let lighting = AdaptiveLighting::default();
        if let Some(c) = lightbulb.characteristic_value_transition_control.as_mut() {
            let lighting = lighting.clone();
            c.on_read(Some(move || Ok(Some(lighting.status()))));
        }

        Ok(Self {
            id,
            accessory_information,
            lightbulb,
            lighting,
        })
    }

    /// The schedule of this light.
    pub fn adaptive_lighting(&self) -> AdaptiveLighting {
        self.lighting.clone()
    }

    /// Keeps the schedule in a file, so that it survives a restart, and takes up the one that is there.
    pub async fn persist_to(&mut self, path: impl Into<PathBuf>) -> io::Result<()> {
        let lighting = self.adaptive_lighting();
        lighting.persist_to(self, path.into()).await
    }

    /// The bytes last written to the control characteristic. No read callback runs.
    fn control_request(&self) -> Option<Vec<u8>> {
        let c = self
            .lightbulb
            .characteristic_value_transition_control
            .as_ref()?;
        let value = serde_json::to_value(c).ok()?;
        BASE64_STANDARD.decode(value.get("value")?.as_str()?).ok()
    }

    async fn act_on_write(&mut self, iid: u64) -> io::Result<()> {
        let lighting = self.adaptive_lighting();
        let control = self
            .lightbulb
            .characteristic_value_transition_control
            .as_ref()
            .map(|c| c.get_id());
        let brightness = self.lightbulb.brightness.as_ref().map(|c| c.get_id());
        let temperature = self
            .lightbulb
            .color_temperature
            .as_ref()
            .map(|c| c.get_id());
        if control == Some(iid) {
            let request = self
                .control_request()
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
            let response = lighting.control(self, &request).await?;
            if let Some(c) = self
                .lightbulb
                .characteristic_value_transition_control
                .as_mut()
            {
                let response = wire_value(&Format::Tlv8, json!(response));
                HapCharacteristic::publish_value(c, response)
                    .await
                    .map_err(io::Error::other)?;
            }
        } else if brightness == Some(iid) {
            lighting.apply(self).await;
        } else if temperature == Some(iid) {
            // A colour temperature chosen by hand ends the schedule.
            lighting.stop(self).await;
        }
        Ok(())
    }
}

impl HapAccessory for AdaptiveLightbulbAccessory {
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
        vec![&self.accessory_information, &self.lightbulb]
    }

    fn get_mut_services(&mut self) -> Vec<&mut dyn HapService> {
        vec![&mut self.accessory_information, &mut self.lightbulb]
    }

    fn written(&mut self, iid: u64, _connection: u64) -> Option<BoxFuture<'_, io::Result<()>>> {
        Some(self.act_on_write(iid).boxed())
    }
}

impl Serialize for AdaptiveLightbulbAccessory {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("HapAccessory", 2)?;
        state.serialize_field("aid", &self.get_id())?;
        state.serialize_field("services", &self.get_services())?;
        state.end()
    }
}
