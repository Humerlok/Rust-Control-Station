//! The Windows joystick reader: DirectInput 8, as Mission Planner used. It reads in the
//! background (no window focus needed, which matters because the WGI backend of `gilrs` delivered
//! nothing inside the Tauri webview), supports 8 axes, 128 buttons and the POV hat, and reports the
//! real product name.
//!
//! One thread owns every COM object. It rescans the attached game controllers once a second
//! (hot-plug) and polls the state of each one every [`POLL`]. A device that cannot be read, even
//! after a re-acquire, is reported as disconnected (never as "still at its last value"), so the
//! joystick service releases the override.
//!
//! Codes: an axis code is its slot in `DIJOYSTATE2` (0 X, 1 Y, 2 Z, 3 Rx, 4 Ry, 5 Rz, 6 and 7
//! sliders), a button code is its index. Only the axes and buttons the device has are listed. The
//! first hat is the POV. The Xbox 360 pad exposes both triggers on one axis (Z), as it did in
//! Mission Planner.
use std::{
    ffi::c_void,
    mem::{size_of, zeroed},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};

use control_station_joystick::InputSnapshot;
use windows::{
    core::{w, Interface, BOOL, GUID},
    Win32::{
        Devices::HumanInterfaceDevice::{
            DirectInput8Create, GUID_Button, GUID_RxAxis, GUID_RyAxis, GUID_RzAxis, GUID_Slider,
            GUID_XAxis, GUID_YAxis, GUID_ZAxis, IDirectInput8W, IDirectInputDevice8W,
            DI8DEVCLASS_GAMECTRL, DIDATAFORMAT, DIDEVCAPS, DIDEVICEINSTANCEW,
            DIDEVICEOBJECTINSTANCEW, DIDFT_ANYINSTANCE, DIDFT_AXIS, DIDFT_BUTTON, DIDFT_POV,
            DIDF_ABSAXIS, DIEDFL_ATTACHEDONLY, DIJOYSTATE2, DIOBJECTDATAFORMAT, DIPH_BYOFFSET,
            DIPROPHEADER, DIPROPRANGE, DISCL_BACKGROUND, DISCL_NONEXCLUSIVE, GUID_POV,
        },
        Foundation::{E_FAIL, HWND},
        System::{
            Com::{CoInitializeEx, COINIT_MULTITHREADED},
            LibraryLoader::GetModuleHandleW,
        },
        UI::WindowsAndMessaging::{CreateWindowExW, GetDesktopWindow, WINDOW_EX_STYLE, WS_POPUP},
    },
};

use crate::{
    joystick_input::{make_names_unique, normalise, DeviceState, InputSource, POLL},
    types::DeviceInfo,
};

/// How often the attached game controllers are listed again (plug and unplug).
const RESCAN: Duration = Duration::from_secs(1);
/// `DIDFT_OPTIONAL`: the device may lack this object and still accept the data format.
const DIDFT_OPTIONAL: u32 = 0x8000_0000;
/// `DIDOI_ASPECTPOSITION`: the axis reports a position.
const DIDOI_ASPECTPOSITION: u32 = 0x0000_0100;
/// `MAKEDIPROP(4)`: the property id `DIPROP_RANGE`, an integer passed where a GUID pointer goes.
const DIPROP_RANGE: usize = 4;
/// The range every axis is asked to report; the device may answer with another, which is read back.
const WANTED_RANGE: (i32, i32) = (-1000, 1000);
const AXIS_SLOTS: usize = 8;
const BUTTON_SLOTS: usize = 128;
/// Bit 7 of a button byte is set while the button is pressed.
const PRESSED: u8 = 0x80;
/// How long [`InputSource::devices`] waits for the first scan after the reader starts.
const FIRST_SCAN_WAIT: Duration = Duration::from_millis(600);

struct Shared {
    devices: Vec<DeviceState>,
    /// The reader thread last read the devices.
    heartbeat: Instant,
    /// The first scan of the attached controllers has finished.
    scanned: bool,
}

/// Reads joysticks with DirectInput on a thread of its own, started on first use.
pub struct DirectInputSource {
    shared: Arc<Mutex<Shared>>,
    started: AtomicBool,
}

impl Default for DirectInputSource {
    fn default() -> Self {
        Self::new()
    }
}

impl DirectInputSource {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                devices: Vec::new(),
                heartbeat: Instant::now(),
                scanned: false,
            })),
            started: AtomicBool::new(false),
        }
    }

    /// Starts the reader thread once and, the first time, waits for its first scan so a list
    /// asked for right away is not empty.
    fn ensure_started(&self) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("joystick-input".into())
            .spawn(move || reader(weak));
        if let Err(error) = spawned {
            eprintln!("could not start the joystick reader: {error}");
            return;
        }
        let deadline = Instant::now() + FIRST_SCAN_WAIT;
        while Instant::now() < deadline && !self.lock().scanned {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().expect("joystick state lock")
    }
}

impl InputSource for DirectInputSource {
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

/// The controllers the reader knows, in parallel vectors (index = slot). A slot outlives the
/// device so the same controller plugged again gets its slot back.
#[derive(Default)]
struct Bank {
    guids: Vec<GUID>,
    handles: Vec<Option<IDirectInputDevice8W>>,
    bases: Vec<String>,
    states: Vec<DeviceState>,
}

impl Bank {
    fn slot_of(&mut self, guid: &GUID, name: &str) -> usize {
        if let Some(slot) = self.guids.iter().position(|known| known == guid) {
            return slot;
        }
        self.guids.push(*guid);
        self.handles.push(None);
        self.bases.push(name.to_owned());
        self.states.push(DeviceState::default());
        self.guids.len() - 1
    }

    fn lose(&mut self, slot: usize) {
        self.handles[slot] = None;
        let state = &mut self.states[slot];
        state.connected = false;
        state.axes.clear();
        state.buttons.clear();
        state.pov = (0, 0);
    }

    /// The names the UI shows: the product name, with " (2)" for identical devices.
    fn rename(&mut self) {
        for (state, base) in self.states.iter_mut().zip(&self.bases) {
            state.name.clone_from(base);
        }
        make_names_unique(&mut self.states);
    }
}

fn reader(shared: Weak<Mutex<Shared>>) {
    // SAFETY: every COM object lives on this thread only; the calls follow the DirectInput 8
    // contract (device created, data format and cooperative level set, then acquired).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let window = HWND::default();
        let hinstance = GetModuleHandleW(None).map(|module| module.into()).ok();
        let Some(hinstance) = hinstance else {
            eprintln!("joystick input unavailable: no module handle");
            return;
        };
        let mut raw: *mut c_void = std::ptr::null_mut();
        if let Err(error) = DirectInput8Create(
            hinstance,
            0x0800,
            &IDirectInput8W::IID,
            &mut raw,
            None::<&windows::core::IUnknown>,
        ) {
            eprintln!("joystick input unavailable: {error}");
            return;
        }
        let input = IDirectInput8W::from_raw(raw);
        // A window owned by this thread, hidden, only so DirectInput accepts the background
        // cooperative level (the desktop window is the fallback).
        let window = hidden_window().unwrap_or(window);

        let mut bank = Bank::default();
        let mut last_scan: Option<Instant> = None;
        loop {
            if last_scan.is_none_or(|at| at.elapsed() >= RESCAN) {
                rescan(&input, window, &mut bank);
                last_scan = Some(Instant::now());
            }
            for slot in 0..bank.handles.len() {
                let Some(device) = bank.handles[slot].as_ref() else {
                    continue;
                };
                match read_state(device) {
                    Ok(state) => apply_state(&mut bank.states[slot], &state),
                    Err(_) => {
                        bank.lose(slot);
                        bank.rename();
                    }
                }
            }
            let Some(shared) = shared.upgrade() else {
                return;
            };
            {
                let mut shared = shared.lock().expect("joystick state lock");
                shared.devices.clone_from(&bank.states);
                shared.heartbeat = Instant::now();
                shared.scanned = true;
            }
            std::thread::sleep(POLL);
        }
    }
}

unsafe fn hidden_window() -> Option<HWND> {
    // "STATIC" is a window class every process has; it is never shown.
    CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("STATIC"),
        w!("Rust Control Station joystick"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        None,
        None,
        None,
        None,
    )
    .ok()
    .or_else(|| Some(GetDesktopWindow()))
}

/// Lists the attached game controllers, opens the new ones and forgets the ones that left.
unsafe fn rescan(input: &IDirectInput8W, window: HWND, bank: &mut Bank) {
    let mut found: Vec<(GUID, String)> = Vec::new();
    let listed = input.EnumDevices(
        DI8DEVCLASS_GAMECTRL,
        Some(collect_device),
        (&raw mut found).cast(),
        DIEDFL_ATTACHEDONLY,
    );
    if listed.is_err() {
        return;
    }
    for slot in 0..bank.guids.len() {
        let attached = found.iter().any(|(guid, _)| *guid == bank.guids[slot]);
        if bank.handles[slot].is_some() && !attached {
            bank.lose(slot);
        }
    }
    for (guid, name) in &found {
        let slot = bank.slot_of(guid, name);
        if bank.handles[slot].is_some() {
            continue;
        }
        match open_device(input, window, guid) {
            Ok((device, state)) => {
                bank.handles[slot] = Some(device);
                bank.states[slot] = state;
            }
            Err(error) => eprintln!("could not open the joystick {name}: {error}"),
        }
    }
    bank.rename();
}

unsafe extern "system" fn collect_device(
    instance: *mut DIDEVICEINSTANCEW,
    context: *mut c_void,
) -> BOOL {
    let found = &mut *context.cast::<Vec<(GUID, String)>>();
    let instance = &*instance;
    found.push((
        instance.guidInstance,
        wide_to_string(&instance.tszProductName),
    ));
    BOOL(1)
}

unsafe extern "system" fn collect_axis(
    object: *mut DIDEVICEOBJECTINSTANCEW,
    context: *mut c_void,
) -> BOOL {
    let offsets = &mut *context.cast::<Vec<u32>>();
    offsets.push((*object).dwOfs);
    BOOL(1)
}

fn wide_to_string(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end]).trim().to_owned()
}

/// Creates the device, gives it the `DIJOYSTATE2` layout, asks for background access, learns the
/// axes it has and their ranges, and acquires it.
unsafe fn open_device(
    input: &IDirectInput8W,
    window: HWND,
    guid: &GUID,
) -> windows::core::Result<(IDirectInputDevice8W, DeviceState)> {
    let mut created: Option<IDirectInputDevice8W> = None;
    input.CreateDevice(guid, &mut created, None::<&windows::core::IUnknown>)?;
    let device = created.ok_or_else(|| windows::core::Error::from(E_FAIL))?;

    // `c_dfDIJoystick2` is not exported by the `windows` crate: the same layout, built by hand.
    // Every object is optional so a device without, say, a slider still accepts the format.
    let axis_guids = [
        GUID_XAxis,
        GUID_YAxis,
        GUID_ZAxis,
        GUID_RxAxis,
        GUID_RyAxis,
        GUID_RzAxis,
        GUID_Slider,
        GUID_Slider,
    ];
    let pov_guid = GUID_POV;
    let button_guid = GUID_Button;
    let mut objects: Vec<DIOBJECTDATAFORMAT> = Vec::with_capacity(AXIS_SLOTS + 4 + BUTTON_SLOTS);
    for (index, axis) in axis_guids.iter().enumerate() {
        objects.push(DIOBJECTDATAFORMAT {
            pguid: axis,
            dwOfs: (index * 4) as u32,
            dwType: DIDFT_OPTIONAL | DIDFT_AXIS | DIDFT_ANYINSTANCE,
            dwFlags: DIDOI_ASPECTPOSITION,
        });
    }
    for index in 0..4u32 {
        objects.push(DIOBJECTDATAFORMAT {
            pguid: &pov_guid,
            dwOfs: 32 + index * 4,
            dwType: DIDFT_OPTIONAL | DIDFT_POV | DIDFT_ANYINSTANCE,
            dwFlags: 0,
        });
    }
    for index in 0..BUTTON_SLOTS as u32 {
        objects.push(DIOBJECTDATAFORMAT {
            pguid: &button_guid,
            dwOfs: 48 + index,
            dwType: DIDFT_OPTIONAL | DIDFT_BUTTON | DIDFT_ANYINSTANCE,
            dwFlags: 0,
        });
    }
    let mut format = DIDATAFORMAT {
        dwSize: size_of::<DIDATAFORMAT>() as u32,
        dwObjSize: size_of::<DIOBJECTDATAFORMAT>() as u32,
        dwFlags: DIDF_ABSAXIS,
        dwDataSize: size_of::<DIJOYSTATE2>() as u32,
        dwNumObjs: objects.len() as u32,
        rgodf: objects.as_mut_ptr(),
    };
    device.SetDataFormat(&mut format)?;
    device.SetCooperativeLevel(window, DISCL_BACKGROUND | DISCL_NONEXCLUSIVE)?;

    let mut caps = DIDEVCAPS {
        dwSize: size_of::<DIDEVCAPS>() as u32,
        ..Default::default()
    };
    device.GetCapabilities(&mut caps)?;

    let mut offsets: Vec<u32> = Vec::new();
    device.EnumObjects(Some(collect_axis), (&raw mut offsets).cast(), DIDFT_AXIS)?;
    let mut state = DeviceState {
        connected: true,
        ..DeviceState::default()
    };
    for offset in offsets {
        if offset % 4 != 0 || offset as usize >= AXIS_SLOTS * 4 {
            continue;
        }
        let code = offset / 4;
        state.axis_codes.push(code);
        state.ranges.insert(code, axis_range(&device, offset));
    }
    state.axis_codes.sort_unstable();
    state.axis_codes.dedup();
    state.button_codes = (0..caps.dwButtons.min(BUTTON_SLOTS as u32)).collect();

    // Acquiring can fail now and succeed on the first read (see `read_state`).
    let _ = device.Acquire();
    Ok((device, state))
}

/// Asks the axis at `offset` for [`WANTED_RANGE`] and reads back what it will really report.
unsafe fn axis_range(device: &IDirectInputDevice8W, offset: u32) -> (i32, i32) {
    let mut property = DIPROPRANGE {
        diph: DIPROPHEADER {
            dwSize: size_of::<DIPROPRANGE>() as u32,
            dwHeaderSize: size_of::<DIPROPHEADER>() as u32,
            dwObj: offset,
            dwHow: DIPH_BYOFFSET,
        },
        lMin: WANTED_RANGE.0,
        lMax: WANTED_RANGE.1,
    };
    let id = DIPROP_RANGE as *const GUID;
    let _ = device.SetProperty(id, &mut property.diph);
    property.lMin = 0;
    property.lMax = 0;
    match device.GetProperty(id, &mut property.diph) {
        Ok(()) if property.lMax > property.lMin => (property.lMin, property.lMax),
        _ => (0, 65535),
    }
}

/// Polls the device and reads its state. A device that is not acquired (or lost the acquisition)
/// is acquired again once; an error after that means it cannot be read.
unsafe fn read_state(device: &IDirectInputDevice8W) -> windows::core::Result<DIJOYSTATE2> {
    let mut last = None;
    for _ in 0..2 {
        let mut state: DIJOYSTATE2 = zeroed();
        let read = device.Poll().and_then(|()| {
            device.GetDeviceState(
                size_of::<DIJOYSTATE2>() as u32,
                (&raw mut state).cast::<c_void>(),
            )
        });
        match read {
            Ok(()) => return Ok(state),
            Err(error) => {
                last = Some(error);
                device.Acquire()?;
            }
        }
    }
    Err(last.expect("two attempts were made"))
}

/// Copies a raw `DIJOYSTATE2` into the device state.
fn apply_state(device: &mut DeviceState, state: &DIJOYSTATE2) {
    let raw = [
        state.lX,
        state.lY,
        state.lZ,
        state.lRx,
        state.lRy,
        state.lRz,
        state.rglSlider[0],
        state.rglSlider[1],
    ];
    for index in 0..device.axis_codes.len() {
        let code = device.axis_codes[index];
        let Some(value) = raw.get(code as usize) else {
            continue;
        };
        let (min, max) = device.ranges.get(&code).copied().unwrap_or((0, 65535));
        device.axes.insert(code, normalise(*value, min, max));
    }
    device.buttons.clear();
    for index in 0..device.button_codes.len() {
        let code = device.button_codes[index];
        if state
            .rgbButtons
            .get(code as usize)
            .is_some_and(|byte| byte & PRESSED != 0)
        {
            device.buttons.insert(code);
        }
    }
    device.pov = pov_from(state.rgdwPOV[0]);
}

/// A DirectInput POV value (hundredths of a degree clockwise from up, low word 0xFFFF when
/// centred) as `(x, y)` with y = +1 for up.
fn pov_from(value: u32) -> (i8, i8) {
    if value & 0xFFFF == 0xFFFF {
        return (0, 0);
    }
    let radians = (value as f32 / 100.0).to_radians();
    (radians.sin().round() as i8, radians.cos().round() as i8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pov_hat_is_converted_to_x_and_y() {
        assert_eq!(pov_from(0xFFFF_FFFF), (0, 0));
        assert_eq!(pov_from(0xFFFF), (0, 0));
        assert_eq!(pov_from(0), (0, 1));
        assert_eq!(pov_from(4500), (1, 1));
        assert_eq!(pov_from(9000), (1, 0));
        assert_eq!(pov_from(13500), (1, -1));
        assert_eq!(pov_from(18000), (0, -1));
        assert_eq!(pov_from(22500), (-1, -1));
        assert_eq!(pov_from(27000), (-1, 0));
        assert_eq!(pov_from(31500), (-1, 1));
    }

    #[test]
    fn a_raw_state_becomes_normalised_axes_and_pressed_buttons() {
        let mut device = DeviceState {
            connected: true,
            axis_codes: vec![0, 2],
            button_codes: vec![0, 1, 2],
            ranges: [(0, (-1000, 1000)), (2, (0, 65535))].into_iter().collect(),
            ..DeviceState::default()
        };
        // SAFETY: DIJOYSTATE2 is plain integers; all zeroes is a valid value.
        let mut state: DIJOYSTATE2 = unsafe { zeroed() };
        state.lX = 1000;
        state.lY = 777; // an axis the device does not list is ignored
        state.lZ = 0;
        state.rgbButtons[1] = PRESSED;
        state.rgbButtons[2] = 0x01; // only bit 7 means pressed
        state.rgdwPOV = [9000, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF];
        apply_state(&mut device, &state);
        assert_eq!(device.axes.len(), 2);
        assert_eq!(device.axes[&0], 1.0);
        assert_eq!(device.axes[&2], -1.0);
        assert_eq!(device.buttons.iter().copied().collect::<Vec<_>>(), [1]);
        assert_eq!(device.pov, (1, 0));
        // Released again.
        state.rgbButtons[1] = 0;
        apply_state(&mut device, &state);
        assert!(device.buttons.is_empty());
    }

    /// Opt-in (it touches the real input backend): `cargo test -p control-station-link
    /// joystick_dinput -- --ignored --nocapture` lists the joysticks plugged in.
    #[test]
    #[ignore = "needs a joystick; prints the connected ones"]
    fn the_reader_lists_connected_devices() {
        let source = DirectInputSource::new();
        for device in source.devices() {
            println!(
                "{}: axes {:?}, {} buttons",
                device.name,
                device.axis_codes,
                device.button_codes.len()
            );
            assert!(source.snapshot(&device.name).is_some());
        }
        assert!(source.snapshot("no such device").is_none());
    }
}
