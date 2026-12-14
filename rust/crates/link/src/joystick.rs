//! Joystick control: reads a joystick, mixes it with the profile (`control_station_joystick`) and
//! sends `RC_CHANNELS_OVERRIDE` (or `MANUAL_CONTROL`) to the vehicle at 20 Hz, and runs the
//! profile's button actions. Every safety rule lives here, in the service, not in the shell or
//! the UI:
//!
//! * it refuses to start without a live vehicle, on a log replay (the replay would swallow the
//!   override silently), without a device, or with a device that is not there;
//! * every tick re-checks the vehicle; when the link drops, the vehicle changes, the device goes
//!   away or the service is stopped, it sends a burst of *release* frames to the vehicle it was
//!   overriding and stops;
//! * stale input (no heartbeat from the reader for 300 ms, or a window the shell reported as
//!   unfocused) releases the override once and sends nothing more until the
//!   input is fresh again; the last stick value is never held or repeated;
//! * a channel without a source goes out as "ignore", never as 0 (which would hand it back to the
//!   radio); an axis that has not reported yet is not controlled either;
//! * the control loop never waits for an ACK: button actions run on tasks of their own, and a
//!   failing action only leaves a note in the state message.
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use control_station_commands as commands;
use control_station_joystick::{
    override_wire, ButtonAction, InputSnapshot, JoystickConfig, ManualControl, Mixer, RcRanges,
    CHANNELS, NOT_CONTROLLED, RELEASE_RAW,
};
use control_station_vehicle_state::VehicleId;
use tokio::{
    sync::{broadcast, Notify},
    time::MissedTickBehavior,
};

use crate::{
    calibration::ParamWriter,
    joystick_input::InputSource,
    manager::LinkManager,
    types::{AxisValue, DeviceInfo, JoystickState, LinkError, LinkEvent, LinkState},
};

/// Override rate: 20 Hz, what the legacy tool effectively sent.
pub const TICK: Duration = Duration::from_millis(50);
/// Input older than this is stale.
pub const STALE_AFTER: Duration = Duration::from_millis(300);
/// Release frames sent when control ends, and the gap between them.
pub const RELEASE_BURST: u32 = 5;
pub const RELEASE_GAP: Duration = Duration::from_millis(20);
const DEVICES_REFRESH: Duration = Duration::from_secs(1);
const RANGES_REFRESH: Duration = Duration::from_secs(1);
/// While watching, the state is streamed to the UI at about 10 Hz.
const WATCH_EMIT: Duration = Duration::from_millis(100);
/// How long a failed button action stays in the message.
const NOTE_TTL: Duration = Duration::from_secs(5);

/// The mount's default-mode parameter, newest firmware first (`MNT1_DEFLT_MODE` from 4.3,
/// `MNT_DEFLT_MODE` before, `MNT_MODE` on the oldest).
const MOUNT_MODE_PARAMS: [&str; 3] = ["MNT1_DEFLT_MODE", "MNT_DEFLT_MODE", "MNT_MODE"];

const MSG_ACTIVE: &str = "Joystick active";
const MSG_PENDING: &str = "Move each mapped axis once to take control";

/// Reads one downloaded vehicle parameter (`RCn_MIN`, `MNT_STAB_PAN`, ...); `None` if unknown.
pub type ParamReader = Arc<dyn Fn(&str) -> Option<f64> + Send + Sync>;

fn refusal(text: &str) -> LinkError {
    LinkError::Other(text.to_owned())
}

/// Release frames still to send after control ended.
struct Burst {
    vehicle: VehicleId,
    manual: bool,
    remaining: u32,
    next: Instant,
}

/// The discrete part of the state: a change in it is emitted at once.
#[derive(PartialEq)]
struct Key {
    running: bool,
    watching: bool,
    stale: bool,
    message: String,
    device: Option<String>,
    devices: Vec<DeviceInfo>,
}

struct Inner {
    config: JoystickConfig,
    /// Drives the overrides while running.
    mixer: Mixer,
    /// Drives the live channel bars while only watching (its button events are dropped).
    preview: Mixer,
    running: bool,
    watching: bool,
    watch_device: Option<String>,
    /// The device being used while running.
    device: Option<String>,
    /// The vehicle being overridden; releases go to it even if another one is selected later.
    vehicle: Option<VehicleId>,
    manual: bool,
    stale: bool,
    /// The app window is not focused and the backend delivers nothing then.
    unfocused: bool,
    message: String,
    note: Option<(String, Instant)>,
    burst: Option<Burst>,
    ranges: RcRanges,
    ranges_at: Option<Instant>,
    devices: Vec<DeviceInfo>,
    devices_at: Option<Instant>,
    axes: Vec<AxisValue>,
    buttons: Vec<u32>,
    pov: [i8; 2],
    channels: [u16; CHANNELS],
    /// Channels the last sent frame controlled (to release the ones that stop being controlled).
    controlled: [bool; CHANNELS],
    /// Per channel: release frames still to send after it left the profile or its source.
    leaving: [u32; CHANNELS],
    /// What the last event said apart from the live values, to emit on change.
    last_key: Option<Key>,
    last_emit: Option<Instant>,
}

impl Inner {
    fn new() -> Self {
        let config = JoystickConfig::default();
        Self {
            mixer: Mixer::new(config.clone()),
            preview: Mixer::new(config.clone()),
            config,
            running: false,
            watching: false,
            watch_device: None,
            device: None,
            vehicle: None,
            manual: false,
            stale: false,
            unfocused: false,
            message: String::new(),
            note: None,
            burst: None,
            ranges: RcRanges::default(),
            ranges_at: None,
            devices: Vec::new(),
            devices_at: None,
            axes: Vec::new(),
            buttons: Vec::new(),
            pov: [0, 0],
            channels: [0; CHANNELS],
            controlled: [false; CHANNELS],
            leaving: [0; CHANNELS],
            last_key: None,
            last_emit: None,
        }
    }

    fn open_device(&self) -> Option<&String> {
        if self.running {
            self.device.as_ref()
        } else if self.watching {
            self.watch_device.as_ref()
        } else {
            None
        }
    }

    fn effective_message(&self) -> String {
        match &self.note {
            Some((text, at)) if at.elapsed() < NOTE_TTL => text.clone(),
            _ => self.message.clone(),
        }
    }

    fn state(&self) -> JoystickState {
        JoystickState {
            devices: self.devices.clone(),
            device: self.open_device().cloned(),
            running: self.running,
            watching: self.watching,
            stale: self.running && self.stale,
            message: self.effective_message(),
            axes: self.axes.clone(),
            buttons: self.buttons.clone(),
            pov: self.pov,
            channels: self.channels.to_vec(),
        }
    }

    fn clear_live(&mut self) {
        self.axes.clear();
        self.buttons.clear();
        self.pov = [0, 0];
        self.channels = [0; CHANNELS];
    }
}

struct Shared {
    link: LinkManager,
    params: ParamWriter,
    reader: Mutex<Option<ParamReader>>,
    source: Box<dyn InputSource>,
    inner: Mutex<Inner>,
    events: broadcast::Sender<JoystickState>,
    receiver: Mutex<Option<broadcast::Receiver<LinkEvent>>>,
    /// Wakes the loop when a release burst was scheduled.
    wake: Notify,
}

#[derive(Clone)]
pub struct JoystickService {
    shared: Arc<Shared>,
}

impl JoystickService {
    pub fn new(link: LinkManager, params: ParamWriter, source: Box<dyn InputSource>) -> Self {
        let (events, _) = broadcast::channel(64);
        let receiver = link.subscribe();
        Self {
            shared: Arc::new(Shared {
                link,
                params,
                reader: Mutex::new(None),
                source,
                inner: Mutex::new(Inner::new()),
                events,
                receiver: Mutex::new(Some(receiver)),
                wake: Notify::new(),
            }),
        }
    }

    /// Where `RCn_MIN/MAX/TRIM` and `MNT_STAB_PAN` are read from (the parameter cache). Without
    /// one, the default 1000/1500/2000 ranges are used.
    pub fn with_param_reader(self, reader: ParamReader) -> Self {
        *self.shared.reader.lock().expect("joystick reader lock") = Some(reader);
        self
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JoystickState> {
        self.shared.events.subscribe()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.shared.inner.lock().expect("joystick state lock")
    }

    fn read_param(&self, name: &str) -> Option<f64> {
        let reader = self.shared.reader.lock().expect("joystick reader lock");
        reader.as_ref().and_then(|read| read(name))
    }

    /// The joysticks connected now (also refreshes what the state shows).
    pub fn devices(&self) -> Vec<DeviceInfo> {
        let devices = self.shared.source.devices();
        let mut inner = self.lock();
        inner.devices = devices.clone();
        inner.devices_at = Some(Instant::now());
        devices
    }

    pub fn status(&self) -> JoystickState {
        self.lock().state()
    }

    fn emit(&self, inner: &mut Inner) {
        inner.last_key = Some(Self::key(inner));
        inner.last_emit = Some(Instant::now());
        let _ = self.shared.events.send(inner.state());
    }

    fn key(inner: &Inner) -> Key {
        Key {
            running: inner.running,
            watching: inner.watching,
            stale: inner.running && inner.stale,
            message: inner.effective_message(),
            device: inner.open_device().cloned(),
            devices: inner.devices.clone(),
        }
    }

    /// Emits when the discrete state changed, and at 10 Hz while watching.
    fn emit_if_needed(&self, inner: &mut Inner) {
        let changed = inner.last_key.as_ref() != Some(&Self::key(inner));
        let streaming =
            inner.watching && inner.last_emit.is_none_or(|at| at.elapsed() >= WATCH_EMIT);
        if changed || streaming {
            self.emit(inner);
        }
    }

    /// Starts sending overrides. Refuses (with the text the UI shows) when there is no vehicle,
    /// the link is a log replay, no device was chosen or the device is not connected.
    pub fn start(&self, config: JoystickConfig) -> Result<(), LinkError> {
        let (vehicle, _) = self
            .shared
            .link
            .selected_vehicle()
            .map_err(|_| refusal("no vehicle connected"))?;
        if self.shared.link.replay_status().is_some() {
            return Err(refusal("joystick control is not available on a log replay"));
        }
        let config = config.normalized();
        let device = match config.device.clone().filter(|name| !name.is_empty()) {
            Some(name) => name,
            None => return Err(refusal("no joystick selected")),
        };
        if self.shared.source.snapshot(&device).is_none() {
            return Err(refusal("joystick not found"));
        }
        let ranges = self.read_ranges();
        let mut inner = self.lock();
        if inner.running {
            // Already running: apply the profile live instead of restarting.
            drop(inner);
            self.update(config);
            return Ok(());
        }
        // The new session sends overrides again: a pending release of the last one is moot.
        inner.burst = None;
        inner.mixer = Mixer::new(config.clone());
        inner.config = config.clone();
        inner.preview.set_config(config.clone());
        inner.running = true;
        inner.stale = false;
        inner.controlled = [false; CHANNELS];
        inner.leaving = [0; CHANNELS];
        inner.device = Some(device);
        inner.vehicle = Some(vehicle);
        inner.manual = config.manual_control;
        inner.ranges = ranges;
        inner.ranges_at = Some(Instant::now());
        inner.message = MSG_ACTIVE.into();
        inner.note = None;
        self.emit(&mut inner);
        Ok(())
    }

    /// Applies an edited profile live. The device of a running session does not change (stop and
    /// start again for that); switching between RC override and `MANUAL_CONTROL` releases the
    /// channels first.
    pub fn update(&self, config: JoystickConfig) {
        let config = config.normalized();
        let mut inner = self.lock();
        if inner.running && inner.manual != config.manual_control {
            if let Some(vehicle) = inner.vehicle {
                let manual = inner.manual;
                self.begin_release(&mut inner, vehicle, manual);
            }
            inner.manual = config.manual_control;
        }
        inner.mixer.set_config(config.clone());
        inner.preview.set_config(config.clone());
        inner.config = config;
        self.emit_if_needed(&mut inner);
    }

    /// Stops sending and releases the channels. Always allowed.
    pub fn stop(&self) {
        let mut inner = self.lock();
        if inner.running {
            self.drop_control(&mut inner, "Joystick stopped");
            self.emit(&mut inner);
        }
    }

    /// Streams the live axes and buttons of `device` to the UI (the setup pop-up is open); it
    /// sends nothing to the vehicle.
    pub fn watch(&self, enabled: bool, device: Option<String>) {
        let mut inner = self.lock();
        inner.watching = enabled;
        inner.watch_device = if enabled { device } else { None };
        if !enabled && !inner.running {
            inner.clear_live();
        }
        self.emit(&mut inner);
    }

    /// Lets the shell report that the app window lost the focus, which then counts as stale
    /// input. No reader needs it today (DirectInput and evdev both read in the background, so
    /// the joystick keeps working with another window in front); it is for a backend that
    /// stops delivering input to an unfocused window.
    pub fn set_input_focus(&self, focused: bool) {
        self.lock().unfocused = !focused;
    }

    /// Reads `RCn_MIN/MAX/TRIM` from the parameter cache; a channel the cache does not know (or
    /// knows only in part) keeps the defaults.
    fn read_ranges(&self) -> RcRanges {
        let mut ranges = RcRanges::default();
        for channel in 1..=16usize {
            let get = |suffix: &str| self.read_param(&format!("RC{channel}_{suffix}"));
            if let (Some(min), Some(max), Some(trim)) = (get("MIN"), get("MAX"), get("TRIM")) {
                ranges.set(channel, min as i32, max as i32, trim as i32);
            }
        }
        ranges
    }

    /// Sends one release frame now and schedules the rest of the burst.
    fn begin_release(&self, inner: &mut Inner, vehicle: VehicleId, manual: bool) {
        self.send_release(vehicle, manual);
        inner.burst = Some(Burst {
            vehicle,
            manual,
            remaining: RELEASE_BURST - 1,
            next: Instant::now() + RELEASE_GAP,
        });
        self.shared.wake.notify_one();
    }

    /// The frame that gives control back: channels to the radio, or a neutral `MANUAL_CONTROL`.
    /// Errors are ignored on purpose (the link may be gone; the vehicle's own override timeout
    /// covers that).
    fn send_release(&self, vehicle: VehicleId, manual: bool) {
        let message = if manual {
            commands::manual_control_neutral(vehicle.system_id)
        } else {
            commands::rc_channels_release(vehicle)
        };
        let _ = self.shared.link.send(&message);
    }

    /// Ends the session: release burst to the vehicle that was overridden, state back to idle.
    fn drop_control(&self, inner: &mut Inner, reason: &str) {
        if let Some(vehicle) = inner.vehicle.take() {
            let manual = inner.manual;
            self.begin_release(inner, vehicle, manual);
        }
        inner.running = false;
        inner.stale = false;
        inner.device = None;
        inner.message = reason.to_owned();
        inner.note = None;
        if !inner.watching {
            inner.clear_live();
        } else {
            inner.channels = [0; CHANNELS];
        }
    }

    /// Runs the control loop until the link manager goes away. Spawn it once; a second call
    /// returns immediately.
    pub async fn run(&self) {
        let Some(mut events) = self
            .shared
            .receiver
            .lock()
            .expect("joystick receiver lock")
            .take()
        else {
            return;
        };
        let mut tick = tokio::time::interval(TICK);
        // After a stall, do not fire a burst of ticks: that would be a burst of overrides.
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let burst_at = self.lock().burst.as_ref().map(|burst| burst.next);
            let burst_wait = async {
                match burst_at {
                    Some(at) => tokio::time::sleep_until(at.into()).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                event = events.recv() => match event {
                    Ok(LinkEvent::Link(info)) if info.state != LinkState::Connected => {
                        let mut inner = self.lock();
                        if inner.running {
                            self.drop_control(&mut inner, "Released: link lost");
                            self.emit(&mut inner);
                        }
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                _ = tick.tick() => self.on_tick(),
                _ = burst_wait => self.on_burst(),
                _ = self.shared.wake.notified() => {}
            }
        }
    }

    fn on_burst(&self) {
        let mut inner = self.lock();
        let Some(burst) = inner.burst.as_mut() else {
            return;
        };
        let (vehicle, manual) = (burst.vehicle, burst.manual);
        burst.remaining -= 1;
        let done = burst.remaining == 0;
        burst.next = Instant::now() + RELEASE_GAP;
        if done {
            inner.burst = None;
        }
        drop(inner);
        self.send_release(vehicle, manual);
    }

    /// One 50 ms step of the loop (public for tests that drive the service without the loop).
    pub fn on_tick(&self) {
        let mut inner = self.lock();
        let now = Instant::now();
        if inner
            .devices_at
            .is_none_or(|at| now.duration_since(at) >= DEVICES_REFRESH)
        {
            inner.devices = self.shared.source.devices();
            inner.devices_at = Some(now);
        }
        if inner.running {
            self.tick_running(&mut inner, now);
        } else if inner.watching {
            self.tick_preview(&mut inner);
        }
        self.emit_if_needed(&mut inner);
    }

    fn refresh_ranges(&self, inner: &mut Inner, now: Instant) {
        if inner
            .ranges_at
            .is_none_or(|at| now.duration_since(at) >= RANGES_REFRESH)
        {
            inner.ranges = self.read_ranges();
            inner.ranges_at = Some(now);
        }
    }

    /// Copies a reading and the mixer output into the live fields the UI shows.
    fn show(inner: &mut Inner, snapshot: &InputSnapshot, rc: &[u16]) {
        inner.axes = snapshot
            .axes
            .iter()
            .map(|(code, value)| AxisValue {
                code: *code,
                value: *value,
            })
            .collect();
        inner.buttons = snapshot.buttons.iter().copied().collect();
        inner.pov = [snapshot.pov.0, snapshot.pov.1];
        for (shown, value) in inner.channels.iter_mut().zip(rc) {
            *shown = if *value == RELEASE_RAW { 0 } else { *value };
        }
    }

    /// Setup pop-up open, nothing being sent: show what the profile would output.
    fn tick_preview(&self, inner: &mut Inner) {
        let Some(device) = inner.watch_device.clone() else {
            inner.clear_live();
            return;
        };
        let Some((snapshot, _)) = self.shared.source.snapshot(&device) else {
            inner.clear_live();
            return;
        };
        self.refresh_ranges(inner, Instant::now());
        let ranges = inner.ranges.clone();
        let out = inner.preview.tick(&snapshot, &ranges);
        Self::show(inner, &snapshot, &out.rc);
    }

    fn tick_running(&self, inner: &mut Inner, now: Instant) {
        // The vehicle is re-checked every tick, never assumed.
        let current = match self.shared.link.selected_vehicle() {
            Ok((id, _)) => id,
            Err(_) => {
                // The link event and this tick race: say "link lost" whenever the link is
                // down, so the message does not depend on which one is seen first.
                let message = if self.shared.link.link_info().state == LinkState::Connected {
                    "Released: vehicle lost"
                } else {
                    "Released: link lost"
                };
                return self.drop_control(inner, message);
            }
        };
        if inner.vehicle != Some(current) {
            return self.drop_control(inner, "Released: vehicle changed");
        }
        if self.shared.link.replay_status().is_some() {
            return self.drop_control(inner, "Released: replay does not accept joystick control");
        }
        let Some(device) = inner.device.clone() else {
            return self.drop_control(inner, "Released: no joystick selected");
        };
        let Some((snapshot, fresh_at)) = self.shared.source.snapshot(&device) else {
            return self.drop_control(inner, "Released: joystick disconnected");
        };

        let obsolete = now.saturating_duration_since(fresh_at) > STALE_AFTER || inner.unfocused;
        if obsolete {
            if !inner.stale {
                inner.stale = true;
                inner.message = if inner.unfocused {
                    "Released: window lost focus".into()
                } else {
                    "Released: input lost".into()
                };
                inner.channels = [0; CHANNELS];
                // A burst, not one frame: with `RC_OVERRIDE_TIME = -1` the vehicle never lets
                // an override expire, so a single lost packet would leave the stick held.
                self.begin_release(inner, current, inner.manual);
            }
            return;
        }
        if inner.stale {
            // Input is back: forget which buttons were held during the gap so none fires.
            inner.stale = false;
            inner.burst = None;
            inner.controlled = [false; CHANNELS];
            inner.leaving = [0; CHANNELS];
            inner.mixer.reseed_buttons();
            inner.message = MSG_ACTIVE.into();
        }

        self.refresh_ranges(inner, now);
        let ranges = inner.ranges.clone();
        let out = inner.mixer.tick(&snapshot, &ranges);
        let message = if inner.manual {
            let ManualControl {
                x,
                y,
                z,
                r,
                buttons,
            } = out.manual;
            commands::manual_control(current.system_id, x, y, z, r, buttons)
        } else {
            let mut wire = override_wire(&out.rc);
            Self::release_leaving(inner, &out.rc, &mut wire);
            commands::rc_channels_override(current, wire)
        };
        match self.shared.link.send(&message) {
            // The send queue is full: skip this frame, the next one carries fresh values.
            Ok(()) | Err(LinkError::Busy) => {}
            Err(error) => {
                return self.drop_control(inner, &format!("Released: {error}"));
            }
        }
        Self::show(inner, &snapshot, &out.rc);
        inner.message = if out.pending { MSG_PENDING } else { MSG_ACTIVE }.into();

        for event in out.events {
            let service = self.clone();
            tokio::spawn(async move {
                if let Err(error) = service
                    .run_action(current, event.action, event.pressed)
                    .await
                {
                    service.note(error);
                }
            });
        }
    }

    /// A channel that was controlled and no longer is (the profile changed under a running
    /// session) must be handed back to the radio: "ignore" would leave the vehicle holding its
    /// last value, for ever when `RC_OVERRIDE_TIME` is -1. It is released for a few frames.
    fn release_leaving(inner: &mut Inner, rc: &[u16; CHANNELS], wire: &mut [u16; CHANNELS]) {
        for (index, value) in rc.iter().enumerate() {
            let controlled = *value != NOT_CONTROLLED && *value != RELEASE_RAW;
            if controlled {
                inner.leaving[index] = 0;
            } else if inner.controlled[index] {
                inner.leaving[index] = RELEASE_BURST;
            }
            inner.controlled[index] = controlled;
            if inner.leaving[index] > 0 {
                inner.leaving[index] -= 1;
                // Channels 1-8 release with 0, channels 9-18 with UINT16_MAX - 1.
                wire[index] = if index < 8 { 0 } else { u16::MAX - 1 };
            }
        }
    }

    /// Leaves a short-lived text in the state message (a failed button action).
    fn note(&self, text: String) {
        let mut inner = self.lock();
        inner.note = Some((text, Instant::now()));
        self.emit(&mut inner);
    }

    /// Runs one button action. Never called from inside the loop: it waits for ACKs.
    async fn run_action(
        &self,
        vehicle: VehicleId,
        action: ButtonAction,
        pressed: bool,
    ) -> Result<(), String> {
        let link = &self.shared.link;
        let command = |message| async move { link.send_command(message).await };
        let result = match action {
            ButtonAction::ChangeMode { mode } => {
                if mode.is_empty() {
                    return Err("no flight mode chosen for this button".into());
                }
                link.set_mode(&mode).await.map(|_| ())
            }
            ButtonAction::SetRelay { relay } => {
                command(commands::do_set_relay(vehicle, relay, pressed)).await
            }
            ButtonAction::RepeatRelay {
                relay,
                repeat,
                time,
            } => command(commands::do_repeat_relay(vehicle, relay, repeat, time)).await,
            ButtonAction::SetServo { servo, pwm } => {
                command(commands::do_set_servo(vehicle, servo, pwm)).await
            }
            ButtonAction::RepeatServo {
                servo,
                pwm,
                repeat,
                delay_ms,
            } => {
                // The profile says milliseconds; the MAVLink parameter is seconds.
                command(commands::do_repeat_servo(
                    vehicle,
                    servo,
                    pwm,
                    repeat,
                    delay_ms / 1000.0,
                ))
                .await
            }
            // No force: a refusal from the pre-arm checks is reported, never overridden.
            ButtonAction::Arm => link.arm(false).await.map(|_| ()),
            ButtonAction::Disarm => link.disarm(false).await.map(|_| ()),
            ButtonAction::DigicamControl => command(commands::do_digicam_control(vehicle)).await,
            ButtonAction::TakeOff { altitude } => match link.set_mode("Guided").await {
                Ok(_) => link.takeoff(altitude).await.map(|_| ()),
                Err(error) => Err(error),
            },
            ButtonAction::MountMode { mode } => {
                // The default-mode parameter was renamed with the firmware generation: take
                // the one this vehicle has, and never write a guessed name.
                let Some(name) = MOUNT_MODE_PARAMS
                    .iter()
                    .find(|name| self.read_param(name).is_some())
                else {
                    return Err(
                        "the mount mode parameter is not known: download the parameters first"
                            .into(),
                    );
                };
                return (self.shared.params)((*name).into(), f64::from(mode))
                    .await
                    .map(|_| ())
                    .map_err(|e| format!("could not set {name}: {e}"));
            }
            ButtonAction::TogglePanStab => {
                let Some(current) = self.read_param("MNT_STAB_PAN") else {
                    return Err("MNT_STAB_PAN is not known: download the parameters first".into());
                };
                let next = if current > 0.0 { 0.0 } else { 1.0 };
                return (self.shared.params)("MNT_STAB_PAN".into(), next)
                    .await
                    .map(|_| ())
                    .map_err(|e| format!("could not set MNT_STAB_PAN: {e}"));
            }
            ButtonAction::GimbalPntTrack => {
                // The telemetry has no gimbal pointing position yet (`do_set_roi` is ready).
                return Err("gimbal pointing position is not available".into());
            }
            ButtonAction::MountControl0 => {
                command(commands::do_mount_control(vehicle, 0.0, 0.0, 0.0)).await
            }
            // The mixer already moved the button axis.
            ButtonAction::ButtonAxis0 { .. } | ButtonAction::ButtonAxis1 { .. } => Ok(()),
        };
        result.map_err(|e| e.to_string())
    }
}
