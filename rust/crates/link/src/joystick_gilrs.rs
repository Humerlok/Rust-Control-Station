//! The Linux joystick reader: evdev through `gilrs-core` (libudev), without the gamepad layer of
//! `gilrs` because flight sticks and radios in USB mode have no standard layout: we want their raw
//! codes, the complete list of codes per device, and no remapping or dead zones.
//!
//! Events only arrive on change and carry no initial value: an axis is absent from the reading
//! until it moves for the first time (the service treats that as "not controlled").
use std::{
    sync::{Arc, Mutex, Weak},
    time::Instant,
};

use control_station_joystick::InputSnapshot;
use gilrs_core::{native_ev_codes as native, EventType, Gamepad, Gilrs};

use crate::{
    joystick_input::{make_names_unique, normalise, DeviceState, InputSource, POLL},
    types::DeviceInfo,
};

struct Shared {
    /// Indexed by the backend's gamepad id.
    devices: Vec<DeviceState>,
    /// The reader thread last looked at the devices.
    heartbeat: Instant,
}

/// Reads joysticks with `gilrs-core` on a thread of its own, started on first use.
pub struct GilrsSource {
    shared: Arc<Mutex<Shared>>,
    started: Mutex<bool>,
}

impl Default for GilrsSource {
    fn default() -> Self {
        Self::new()
    }
}

impl GilrsSource {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                devices: Vec::new(),
                heartbeat: Instant::now(),
            })),
            started: Mutex::new(false),
        }
    }

    /// Starts the reader thread once. `Gilrs` is created inside it because the platform
    /// objects must live on the thread that uses them.
    fn ensure_started(&self) {
        let mut started = self.started.lock().expect("joystick start lock");
        if *started {
            return;
        }
        *started = true;
        let weak = Arc::downgrade(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("joystick-input".into())
            .spawn(move || reader(weak));
        if let Err(error) = spawned {
            eprintln!("could not start the joystick reader: {error}");
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().expect("joystick state lock")
    }
}

impl InputSource for GilrsSource {
    fn devices(&self) -> Vec<DeviceInfo> {
        self.ensure_started();
        self.lock()
            .devices
            .iter()
            .filter(|device| device.connected)
            .map(DeviceState::info)
            .collect()
    }

    fn snapshot(&self, device: &str) -> Option<(InputSnapshot, Instant)> {
        self.ensure_started();
        let shared = self.lock();
        let device = shared
            .devices
            .iter()
            .find(|d| d.connected && d.name == device)?;
        Some((device.snapshot(), shared.heartbeat))
    }
}

/// The POV hat from the hat axes (evdev) and the d-pad buttons. y is +1 for up: the backends
/// report up as a negative axis value.
fn pov_of(device: &DeviceState) -> (i8, i8) {
    let axis = |code: u32| device.axes.get(&code).map_or(0, |v| v.round() as i8);
    let pressed = |code: u32| i8::from(device.buttons.contains(&code));
    let x = axis(native::AXIS_DPADX.into_u32()) + pressed(native::BTN_DPAD_RIGHT.into_u32())
        - pressed(native::BTN_DPAD_LEFT.into_u32());
    let y = -axis(native::AXIS_DPADY.into_u32()) + pressed(native::BTN_DPAD_UP.into_u32())
        - pressed(native::BTN_DPAD_DOWN.into_u32());
    (x.clamp(-1, 1), y.clamp(-1, 1))
}

fn describe(gamepad: &Gamepad) -> DeviceState {
    let axes = gamepad.axes();
    let mut axis_codes: Vec<u32> = axes.iter().map(|c| c.into_u32()).collect();
    axis_codes.sort_unstable();
    let mut button_codes: Vec<u32> = gamepad.buttons().iter().map(|c| c.into_u32()).collect();
    button_codes.sort_unstable();
    let ranges = axes
        .iter()
        .filter_map(|code| {
            gamepad
                .axis_info(*code)
                .map(|info| (code.into_u32(), (info.min, info.max)))
        })
        .collect();
    DeviceState {
        name: gamepad.name().to_owned(),
        connected: gamepad.is_connected(),
        axis_codes,
        button_codes,
        ranges,
        ..DeviceState::default()
    }
}

fn refresh(gilrs: &Gilrs, shared: &mut Shared, id: usize) {
    let Some(gamepad) = gilrs.gamepad(id) else {
        return;
    };
    let state = describe(gamepad);
    if shared.devices.len() <= id {
        shared.devices.resize_with(id + 1, DeviceState::default);
    }
    shared.devices[id] = state;
    // The base names are recomputed from the OS names each time a device (re)appears.
    for index in 0..shared.devices.len() {
        if let Some(gp) = gilrs.gamepad(index) {
            shared.devices[index].name = gp.name().to_owned();
        }
    }
    make_names_unique(&mut shared.devices);
}

fn reader(shared: Weak<Mutex<Shared>>) {
    let mut gilrs = match Gilrs::new() {
        Ok(gilrs) => gilrs,
        Err(error) => {
            // No backend (or no permission): the list stays empty and the UI says so.
            eprintln!("joystick input unavailable: {error}");
            return;
        }
    };
    if let Some(shared) = shared.upgrade() {
        let mut shared = shared.lock().expect("joystick state lock");
        for id in 0..gilrs.last_gamepad_hint() {
            refresh(&gilrs, &mut shared, id);
        }
    }
    loop {
        // Blocks up to POLL, then drains what else is queued.
        let mut next = gilrs.next_event_blocking(Some(POLL));
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let mut shared = shared.lock().expect("joystick state lock");
        while let Some(event) = next {
            apply(&gilrs, &mut shared, event);
            next = gilrs.next_event();
        }
        shared.heartbeat = Instant::now();
    }
}

fn apply(gilrs: &Gilrs, shared: &mut Shared, event: gilrs_core::Event) {
    match event.event {
        EventType::Connected => refresh(gilrs, shared, event.id),
        EventType::Disconnected => {
            if let Some(device) = shared.devices.get_mut(event.id) {
                device.connected = false;
                device.axes.clear();
                device.buttons.clear();
                device.pov = (0, 0);
            }
        }
        EventType::ButtonPressed(code) | EventType::ButtonReleased(code) => {
            let pressed = matches!(event.event, EventType::ButtonPressed(_));
            if let Some(device) = shared.devices.get_mut(event.id) {
                let code = code.into_u32();
                if pressed {
                    device.buttons.insert(code);
                } else {
                    device.buttons.remove(&code);
                }
                device.pov = pov_of(device);
            }
        }
        EventType::AxisValueChanged(value, code) => {
            if let Some(device) = shared.devices.get_mut(event.id) {
                let code = code.into_u32();
                let (min, max) = device
                    .ranges
                    .get(&code)
                    .copied()
                    .unwrap_or((i32::from(i16::MIN), i32::from(i16::MAX)));
                device.axes.insert(code, normalise(value, min, max));
                device.pov = pov_of(device);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Opt-in (it touches the real input backend): `cargo test -p control-station-link
    /// joystick_gilrs -- --ignored --nocapture` lists the joysticks plugged in.
    #[test]
    #[ignore = "needs the real input backend; prints the connected joysticks"]
    fn the_reader_lists_connected_devices() {
        let source = GilrsSource::new();
        source.devices();
        std::thread::sleep(Duration::from_millis(300));
        for device in source.devices() {
            println!(
                "{}: {} axes, {} buttons",
                device.name,
                device.axis_codes.len(),
                device.button_codes.len()
            );
            assert!(source.snapshot(&device.name).is_some());
        }
        assert!(source.snapshot("no such device").is_none());
    }

    fn device_with(axes: &[(u32, f32)], buttons: &[u32]) -> DeviceState {
        DeviceState {
            connected: true,
            axes: axes.iter().copied().collect(),
            buttons: buttons.iter().copied().collect(),
            ..DeviceState::default()
        }
    }

    #[test]
    fn the_hat_reads_up_as_positive_y_from_axes_and_dpad_buttons() {
        let x = native::AXIS_DPADX.into_u32();
        let y = native::AXIS_DPADY.into_u32();
        // The backends report up as a negative y.
        assert_eq!(pov_of(&device_with(&[(x, 0.0), (y, -1.0)], &[])), (0, 1));
        assert_eq!(pov_of(&device_with(&[(x, 1.0), (y, 1.0)], &[])), (1, -1));
        assert_eq!(pov_of(&device_with(&[], &[])), (0, 0));
        let up = native::BTN_DPAD_UP.into_u32();
        let left = native::BTN_DPAD_LEFT.into_u32();
        assert_eq!(pov_of(&device_with(&[], &[up, left])), (-1, 1));
    }
}
