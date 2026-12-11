//! Where joystick readings come from. [`InputSource`] is what the joystick service needs (the
//! device list and the latest reading of one device). The operating-system readers implement it:
//! DirectInput on Windows (`joystick_dinput.rs`, like Mission Planner) and evdev through
//! `gilrs-core` on Linux (`joystick_gilrs.rs`); the tests plug a fake in.
//!
//! Things the service must know about the readers:
//!
//! * The freshness time is the reader thread's own heartbeat (it is alive and the device is
//!   connected), **not** the time of the last change, because a stick held still produces none.
//! * A device that stops answering is reported as not connected, never as "still at its last
//!   value": the service releases the override when the device is lost.
//! * The Linux reader only knows an axis after it first moves (evdev events carry no initial
//!   value); the Windows one reads the whole state, so every axis is present from the first poll.
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

use control_station_joystick::InputSnapshot;

use crate::types::DeviceInfo;

/// A joystick backend. Implementations must be cheap to call from the service's 50 ms loop.
pub trait InputSource: Send + Sync {
    /// Every joystick currently connected.
    fn devices(&self) -> Vec<DeviceInfo>;

    /// The latest reading of the device called `device` and the time it was last known to be
    /// current (a poll heartbeat, not the time of the last change). `None` when the device is not
    /// connected.
    fn snapshot(&self, device: &str) -> Option<(InputSnapshot, Instant)>;
}

/// How often a reader thread refreshes its heartbeat and looks at the devices.
pub(crate) const POLL: Duration = Duration::from_millis(20);

/// What a reader thread knows about one device.
#[derive(Default, Clone)]
pub(crate) struct DeviceState {
    pub name: String,
    pub connected: bool,
    pub axis_codes: Vec<u32>,
    pub button_codes: Vec<u32>,
    /// Raw `(min, max)` of each axis, to normalise its values to -1..1.
    pub ranges: BTreeMap<u32, (i32, i32)>,
    pub axes: BTreeMap<u32, f32>,
    pub buttons: BTreeSet<u32>,
    /// The POV hat, `(x, y)` with y = +1 for up.
    pub pov: (i8, i8),
}

impl DeviceState {
    pub(crate) fn info(&self) -> DeviceInfo {
        DeviceInfo {
            name: self.name.clone(),
            axis_codes: self.axis_codes.clone(),
            button_codes: self.button_codes.clone(),
        }
    }

    pub(crate) fn snapshot(&self) -> InputSnapshot {
        InputSnapshot {
            axes: self.axes.clone(),
            buttons: self.buttons.clone(),
            pov: self.pov,
        }
    }
}

/// Scales a raw axis value to -1..1 with the axis's own range.
pub(crate) fn normalise(value: i32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    let span = f64::from(max) - f64::from(min);
    let position = (f64::from(value) - f64::from(min)) / span;
    ((position * 2.0 - 1.0) as f32).clamp(-1.0, 1.0)
}

/// Two identical sticks would share a name; the second one becomes "Name (2)" and so on. Expects
/// the plain names the operating system reports.
pub(crate) fn make_names_unique(devices: &mut [DeviceState]) {
    let bases: Vec<String> = devices.iter().map(|d| d.name.clone()).collect();
    for index in 0..devices.len() {
        if !devices[index].connected {
            continue;
        }
        let copy = 1
            + (0..index)
                .filter(|earlier| devices[*earlier].connected && bases[*earlier] == bases[index])
                .count();
        if copy > 1 {
            devices[index].name = format!("{} ({copy})", bases[index]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_are_scaled_with_their_own_range() {
        assert_eq!(normalise(-32768, -32768, 32767), -1.0);
        assert_eq!(normalise(32767, -32768, 32767), 1.0);
        assert!(normalise(0, -32768, 32767).abs() < 1e-4);
        // A trigger that goes 0..max rests at -1.
        assert_eq!(normalise(0, 0, i32::MAX), -1.0);
        assert_eq!(normalise(i32::MAX, 0, i32::MAX), 1.0);
        // A hat axis.
        assert_eq!(normalise(-1, -1, 1), -1.0);
        assert_eq!(normalise(0, -1, 1), 0.0);
        // Degenerate ranges and wild values never leave -1..1.
        assert_eq!(normalise(5, 3, 3), 0.0);
        assert_eq!(normalise(100_000, -10, 10), 1.0);
    }

    #[test]
    fn identical_devices_get_distinct_names() {
        let mut devices = vec![
            DeviceState {
                name: "Stick".into(),
                connected: true,
                ..DeviceState::default()
            },
            DeviceState {
                name: "Stick".into(),
                connected: true,
                ..DeviceState::default()
            },
            DeviceState {
                name: "Radio".into(),
                connected: true,
                ..DeviceState::default()
            },
            DeviceState {
                name: "Stick".into(),
                connected: true,
                ..DeviceState::default()
            },
        ];
        make_names_unique(&mut devices);
        let names: Vec<_> = devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Stick", "Stick (2)", "Radio", "Stick (3)"]);
    }
}
