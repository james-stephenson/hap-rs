//! Adaptive Lighting: a light follows a schedule of colour temperatures that a controller gives it, warmer or cooler
//! over the day and depending on the brightness. The format follows HAP-NodeJS `AdaptiveLightingController`.
//!
//! [`AdaptiveLightbulbAccessory`](crate::accessory::adaptive_lightbulb::AdaptiveLightbulbAccessory) takes the schedule.
//! [`AdaptiveLighting::run`] follows it.

use std::{
    io,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use log::{debug, error, info};
use serde_json::json;

use crate::{
    HapType,
    accessory::HapAccessory,
    camera::tlv8::{Items, Writer},
    characteristic::HapCharacteristic,
    pointers,
};

/// Milliseconds from 1970 to 2001, which the schedule's start time counts from.
const EPOCH_2001_MS: u64 = 978_307_200_000;

/// Where a schedule is at one moment.
#[derive(Debug)]
struct Point {
    /// How much the colour temperature, in mired, changes for each percent of brightness.
    factor: f32,
    mired: f32,
    /// Milliseconds after the point before this one.
    offset: u64,
    /// Milliseconds the point before this one is held before the change to this one starts.
    hold: u64,
}

/// A schedule as a controller wrote it.
#[derive(Debug)]
pub(crate) struct Transition {
    /// The configuration as written, which a controller reads back.
    config: Vec<u8>,
    parameters: Vec<u8>,
    /// The instance ID of the colour temperature characteristic.
    iid: u64,
    start_ms: u64,
    /// This computer's clock less the controller's.
    clock_offset: i64,
    curve: Vec<Point>,
    brightness_range: (u32, u32),
    update_ms: u64,
    notify_ms: u64,
}

fn invalid<E: Into<Box<dyn std::error::Error + Send + Sync>>>(error: E) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

/// An unsigned integer of 1, 2, 4 or 8 bytes.
fn uint(bytes: &[u8]) -> io::Result<u64> {
    if !matches!(bytes.len(), 1 | 2 | 4 | 8) {
        return Err(invalid("an integer of an unknown size"));
    }
    let mut full = [0; 8];
    full[..bytes.len()].copy_from_slice(bytes);
    Ok(u64::from_le_bytes(full))
}

fn uint_bytes(value: u64) -> Vec<u8> {
    let size = match value {
        0..=0xff => 1,
        0x100..=0xffff => 2,
        0x1_0000..=0xffff_ffff => 4,
        _ => 8,
    };
    value.to_le_bytes()[..size].to_vec()
}

fn float(bytes: [u8; 4]) -> io::Result<f32> {
    let value = f32::from_le_bytes(bytes);
    if value.is_finite() {
        Ok(value)
    } else {
        Err(invalid("a number that is not finite"))
    }
}

impl Transition {
    /// Reads a configuration. Without a `clock_offset` the schedule is taken to start now.
    fn parse(config: &[u8], clock_offset: Option<i64>, now: u64) -> io::Result<Transition> {
        let items = Items::decode(config).map_err(invalid)?;
        let parameters = items.required(2).map_err(invalid)?;
        let timing = Items::decode(parameters).map_err(invalid)?;
        timing.required_array::<16>(1).map_err(invalid)?;
        let start = u64::from_le_bytes(timing.required_array(2).map_err(invalid)?);
        let start_ms = start.saturating_add(EPOCH_2001_MS);
        let curve_items = items.nested(5).map_err(invalid)?;
        let mut curve = Vec::new();
        for entry in curve_items.all(1) {
            let entry = Items::decode(entry).map_err(invalid)?;
            curve.push(Point {
                factor: float(entry.required_array(1).map_err(invalid)?)?,
                mired: float(entry.required_array(2).map_err(invalid)?)?,
                offset: uint(entry.required(3).map_err(invalid)?)?,
                hold: entry.get(4).map(uint).transpose()?.unwrap_or(0),
            });
        }
        if curve.len() < 2 {
            return Err(invalid("a schedule needs two points"));
        }
        let range = curve_items.nested(3).map_err(invalid)?;
        let limit = |kind| -> io::Result<u32> {
            Ok(u32::from_le_bytes(
                range.required_array(kind).map_err(invalid)?,
            ))
        };
        let brightness_range = (limit(1)?, limit(2)?);
        if brightness_range.0 > brightness_range.1 {
            return Err(invalid("an empty brightness range"));
        }
        Ok(Transition {
            config: config.to_vec(),
            parameters: parameters.to_vec(),
            iid: uint(items.required(1).map_err(invalid)?)?,
            start_ms,
            clock_offset: clock_offset.unwrap_or(now as i64 - start_ms as i64),
            curve,
            brightness_range,
            update_ms: items.get(6).map(uint).transpose()?.unwrap_or(60_000),
            notify_ms: uint(items.required(8).map_err(invalid)?)?,
        })
    }

    /// Milliseconds since the start of the schedule, by the controller's clock.
    fn elapsed(&self, now: u64) -> u64 {
        u64::try_from(now as i64 - self.clock_offset - self.start_ms as i64).unwrap_or(0)
    }

    /// The colour temperature for this moment and brightness, or `None` after the end of the schedule.
    fn mired(&self, now: u64, brightness: i64) -> Option<i64> {
        let mut from_time = self.curve.first()?.offset;
        let now = self.elapsed(now).max(from_time);
        for pair in self.curve.windows(2) {
            let (from, to) = (&pair[0], &pair[1]);
            let ramp_start = from_time.saturating_add(to.hold);
            let end = ramp_start.saturating_add(to.offset);
            if now <= end {
                let part = if now <= ramp_start {
                    0.0
                } else {
                    ((now - ramp_start) as f64 / to.offset as f64) as f32
                };
                let mired = from.mired + (to.mired - from.mired) * part;
                let factor = from.factor + (to.factor - from.factor) * part;
                let (min, max) = self.brightness_range;
                let brightness = brightness.clamp(i64::from(min), i64::from(max));
                return Some((mired + factor * brightness as f32).round() as i64);
            }
            from_time = end;
        }
        None
    }

    /// The answer about the running schedule.
    fn status(&self, since_start: u64) -> Vec<u8> {
        let status = Writer::default()
            .item(1, &uint_bytes(self.iid))
            .item(2, &self.parameters)
            .item(3, &uint_bytes(since_start))
            .finish();
        Writer::default().item(1, &status).finish()
    }
}

#[derive(Debug, Default)]
struct State {
    transition: Option<Transition>,
    /// Where the schedule is kept across restarts.
    path: Option<PathBuf>,
    /// When controllers were last told the colour temperature, and what.
    notified: Option<(u64, i64)>,
}

/// The schedule of one light. Clones share it.
#[derive(Clone, Debug, Default)]
pub struct AdaptiveLighting(Arc<Mutex<State>>);

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

/// A characteristic of the lightbulb service.
fn light<'a>(
    accessory: &'a mut dyn HapAccessory,
    hap_type: HapType,
) -> Option<&'a mut dyn HapCharacteristic> {
    accessory
        .get_mut_service(HapType::Lightbulb)?
        .get_mut_characteristic(hap_type)
}

impl AdaptiveLighting {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether a schedule is running.
    pub fn is_active(&self) -> bool {
        self.state().transition.is_some()
    }

    /// Follows the schedule, setting the colour temperature of the accessory as a controller's write does, so that the
    /// application's callbacks run. It never returns: spawn it after adding the accessory to the server.
    pub async fn run(self, accessory: pointers::Accessory) {
        loop {
            self.apply(&mut **accessory.lock().await).await;
            let wait = self
                .state()
                .transition
                .as_ref()
                .map_or(1_000, |t| t.update_ms.clamp(1_000, 3_600_000));
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
    }

    /// Sets the colour temperature the schedule gives for now.
    pub(crate) async fn apply(&self, accessory: &mut dyn HapAccessory) {
        if !self.is_active() {
            return;
        }
        let brightness = match light(accessory, HapType::Brightness) {
            Some(c) => c.get_value().await.ok().and_then(|v| v.as_i64()),
            None => None,
        };
        let now = now_ms();
        let next = {
            let state = self.state();
            let Some(transition) = state.transition.as_ref() else {
                return;
            };
            transition
                .mired(now, brightness.unwrap_or(100))
                .map(|mired| (mired, transition.notify_ms))
        };
        let Some((mired, notify_ms)) = next else {
            info!("adaptive lighting: the schedule has ended");
            self.stop(accessory).await;
            return;
        };
        let Some(temperature) = light(accessory, HapType::ColorTemperature) else {
            return;
        };
        let number = |limit: Option<serde_json::Value>| limit.and_then(|v| v.as_i64());
        let min = number(temperature.get_min_value()).unwrap_or(140);
        let max = number(temperature.get_max_value()).unwrap_or(500).max(min);
        let mired = mired.clamp(min, max);
        let notify = {
            let mut state = self.state();
            let due = state
                .notified
                .is_none_or(|(at, value)| value != mired && now.saturating_sub(at) >= notify_ms);
            if due {
                state.notified = Some((now, mired));
            }
            due
        };
        debug!("adaptive lighting: {mired} mired at {brightness:?} %, notify: {notify}");
        let events = temperature.get_event_notifications();
        if !notify {
            temperature.set_event_notifications(Some(false));
        }
        if let Err(e) = temperature.set_value(json!(mired)).await {
            error!("adaptive lighting: setting the colour temperature failed: {e}");
        }
        temperature.set_event_notifications(events);
    }

    /// Takes a new schedule, or keeps none, and tells controllers how many run.
    async fn replace(&self, accessory: &mut dyn HapAccessory, transition: Option<Transition>) {
        let count = u8::from(transition.is_some());
        {
            let mut state = self.state();
            state.transition = transition;
            state.notified = None;
            save(&state);
        }
        if let Some(c) = light(accessory, HapType::CharacteristicValueActiveTransitionCount) {
            if let Err(e) = c.publish_value(json!(count)).await {
                error!("adaptive lighting: reporting the number of schedules failed: {e}");
            }
        }
    }

    /// Ends the running schedule.
    pub(crate) async fn stop(&self, accessory: &mut dyn HapAccessory) {
        if self.is_active() {
            info!("adaptive lighting: off");
            self.replace(accessory, None).await;
        }
    }

    /// Acts on a write to the control characteristic, and returns the answer. Nothing changes when it fails.
    pub(crate) async fn control(
        &self,
        accessory: &mut dyn HapAccessory,
        request: &[u8],
    ) -> io::Result<Vec<u8>> {
        let items = Items::decode(request).map_err(invalid)?;
        let temperature = light(accessory, HapType::ColorTemperature)
            .ok_or_else(|| invalid("no colour temperature"))?
            .get_id();
        let check = |iid: u64| {
            if iid == temperature {
                Ok(())
            } else {
                Err(invalid("a schedule for another characteristic"))
            }
        };
        let mut response = Writer::default();
        if let Some(read) = items.get(1) {
            let read = Items::decode(read).map_err(invalid)?;
            check(uint(read.required(1).map_err(invalid)?)?)?;
            if let Some(transition) = self.state().transition.as_ref() {
                response = response.item(1, &transition.config);
            }
        }
        if let Some(update) = items.get(2) {
            let update = Items::decode(update).map_err(invalid)?;
            let config = update.required(1).map_err(invalid)?;
            let fields = Items::decode(config).map_err(invalid)?;
            check(uint(fields.required(1).map_err(invalid)?)?)?;
            // Without a schedule, the controller turns Adaptive Lighting off.
            if fields.byte(3).map_err(invalid)?.unwrap_or(0) == 0 {
                self.stop(accessory).await;
                response = response.item(2, &[]);
            } else {
                let transition = Transition::parse(config, None, now_ms())?;
                let status = transition.status(0);
                info!(
                    "adaptive lighting: on, a schedule of {} points",
                    transition.curve.len()
                );
                self.replace(accessory, Some(transition)).await;
                self.apply(accessory).await;
                response = response.item(2, &status);
            }
        }
        Ok(response.finish())
    }

    /// What a read of the control characteristic returns.
    pub(crate) fn status(&self) -> Vec<u8> {
        self.state()
            .transition
            .as_ref()
            .map_or_else(Vec::new, |t| t.status(t.elapsed(now_ms())))
    }

    /// Keeps the schedule in a file, and takes up the one that is there.
    pub(crate) async fn persist_to(
        &self,
        accessory: &mut dyn HapAccessory,
        path: PathBuf,
    ) -> io::Result<()> {
        let saved = match std::fs::read(&path) {
            Ok(saved) => Some(saved),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        self.state().path = Some(path);
        let Some(saved) = saved else {
            return Ok(());
        };
        let parsed = saved
            .split_first_chunk::<8>()
            .ok_or_else(|| invalid("too short"))
            .and_then(|(offset, config)| {
                Transition::parse(config, Some(i64::from_le_bytes(*offset)), now_ms())
            });
        match parsed {
            Ok(transition) => self.replace(accessory, Some(transition)).await,
            Err(e) => error!("adaptive lighting: the saved schedule cannot be read: {e}"),
        }
        Ok(())
    }
}

fn save(state: &State) {
    let Some(path) = &state.path else {
        return;
    };
    let result = match &state.transition {
        Some(t) => {
            let mut saved = t.clock_offset.to_le_bytes().to_vec();
            saved.extend_from_slice(&t.config);
            std::fs::write(path, saved)
        }
        None => match std::fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    };
    if let Err(e) = result {
        error!("adaptive lighting: saving the schedule failed: {e}");
    }
}

#[cfg(test)]
mod tests;
