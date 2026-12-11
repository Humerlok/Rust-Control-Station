//! The joystick-to-RC mixer: turns a device reading into RC channel values (or a `MANUAL_CONTROL`
//! frame) and button events, with the same math as the legacy Mission Planner joystick
//! (`JoystickBase.pickchannel` / `Expo` / `mainloop`):
//!
//! * the axis goes to -500..500 (legacy: raw 0..65535 mapped to -500..500), reverse flips it;
//! * the legacy tent-shaped expo is applied against the channel's `RCn_MIN/TRIM/MAX`;
//! * the result is clamped to `[min, max]`; channel 3 uses `(min + max) / 2` as its trim;
//! * elevons mix channels 1 and 2 around a hard-coded 1500, as the legacy code does;
//! * the POV hat is an integrator (+-500 per tick on a 0..65535 scale), and the two "button
//!   axes" hold a value that button presses and releases move between a minimum and a maximum.
//!
//! Where this deliberately differs from legacy (each is covered by a test):
//! * `Pass` is exactly the channel's trim (legacy sent it through the pipeline and missed the
//!   trim when it was off-centre);
//! * a button axis starts at the middle of the scale (legacy started it at 32767 *as a PWM
//!   value*, i.e. at the maximum until the first press);
//! * an axis the device has not reported yet is "not controlled", never centred;
//! * every slot has its own edge memory (legacy remembered one state per physical button, so a
//!   button assigned to two slots fired only the first), and a button that is already held when
//!   the mixer starts does not fire;
//! * `MANUAL_CONTROL` uses x,y,z,r = channels 1-4 on -1000..1000 with throttle (z) on 0..1000,
//!   and "invalid" for anything unmapped.
//!
//! The mixer is pure: it holds state (hat integrators, button-axis values, edge memory) but does
//! no I/O and never looks at a clock; the caller ticks it every 50 ms, as the legacy loop did.
use crate::{
    config::{AxisSource, ButtonAction, JoystickConfig, BUTTON_SLOTS, CHANNELS},
    input::{InputSnapshot, RcRanges},
};

/// `rc` value for a channel the joystick does not control.
pub const NOT_CONTROLLED: u16 = 0;
/// `rc` value of the explicit "release" source (`UINT16_MAX` on the wire).
pub const RELEASE_RAW: u16 = u16::MAX;
/// `MANUAL_CONTROL` marker for an axis that carries no value.
pub const MANUAL_INVALID: i16 = i16::MAX;

/// Legacy hat starting point and step, on its 0..65535 scale.
const HAT_MID: i32 = 65_535 / 2;
const HAT_STEP: i32 = 500;
const SCALE: f64 = 65_535.0;
/// Elevons mix around this centre whatever the channel trim is (legacy behaviour).
const ELEVON_CENTRE: i32 = 1500;

/// `MANUAL_CONTROL` axes: `i16::MAX` = not carrying a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManualControl {
    pub x: i16,
    pub y: i16,
    pub z: i16,
    pub r: i16,
    /// Bit `n` is set while the button of slot `n` is pressed.
    pub buttons: u16,
}

impl ManualControl {
    /// Nothing controlled and no button pressed: the frame to send when control is dropped.
    pub const INVALID: Self = Self {
        x: MANUAL_INVALID,
        y: MANUAL_INVALID,
        z: MANUAL_INVALID,
        r: MANUAL_INVALID,
        buttons: 0,
    };
}

/// A button went down or up and its action should run.
#[derive(Debug, Clone, PartialEq)]
pub struct ButtonEvent {
    /// Index of the slot in the profile (0-based).
    pub slot: usize,
    pub pressed: bool,
    pub action: ButtonAction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MixerOutput {
    /// PWM per channel in microseconds: [`NOT_CONTROLLED`] (0), [`RELEASE_RAW`] (65535) or a
    /// value in `1..=65533`. This is also the "what is the joystick outputting" view for the UI.
    pub rc: [u16; CHANNELS],
    /// The `MANUAL_CONTROL` view of the same reading (meaningful when the profile asks for it).
    pub manual: ManualControl,
    pub events: Vec<ButtonEvent>,
    /// A mapped axis has not reported yet, so its channel is not controlled for now.
    pub pending: bool,
}

/// RC override wire values for [`MixerOutput::rc`]: a channel that is not controlled becomes
/// "ignore" (`UINT16_MAX` for channels 1-8, where 0 would hand the channel back to the radio;
/// 0 for channels 9-18, where `UINT16_MAX - 1` is the one that releases).
pub fn override_wire(rc: &[u16; CHANNELS]) -> [u16; CHANNELS] {
    let mut wire = *rc;
    for (index, value) in wire.iter_mut().enumerate() {
        if *value == NOT_CONTROLLED {
            *value = if index < 8 { u16::MAX } else { 0 };
        }
    }
    wire
}

/// The legacy `Expo`: `input` is -500..500, the result a PWM value. Positive and negative halves
/// are tent-shaped: the correction grows to 250 and shrinks back to 0 at full deflection, so
/// the end points never move. (`mid` is the trim.)
pub fn expo(input: f64, expo: f64, min: f64, max: f64, mid: f64) -> f64 {
    let multiplier = expo / 100.0;
    if input >= 0.0 {
        let linear = map(input, 0.0, 500.0, mid, max);
        let factor = if input > 250.0 {
            250.0 - (input - 250.0)
        } else {
            input
        };
        linear - factor * multiplier
    } else {
        let linear = map(input, -500.0, 0.0, min, mid);
        let factor = if input < -250.0 {
            -250.0 - (input + 250.0)
        } else {
            input
        };
        linear - factor * multiplier
    }
}

fn map(x: f64, in_min: f64, in_max: f64, out_min: f64, out_max: f64) -> f64 {
    (x - in_min) * (out_max - out_min) / (in_max - in_min) + out_min
}

/// What one channel resolved to before it becomes an `rc` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picked {
    NotControlled,
    /// Its axis has not reported yet.
    Pending,
    Release,
    Pwm(i32),
}

/// Legacy range of a channel in `MANUAL_CONTROL` mode: `(min, max, trim)`.
fn manual_range(index: usize) -> (i32, i32, i32) {
    if index == 2 {
        (0, 1000, 500)
    } else {
        (-1000, 1000, 0)
    }
}

#[derive(Debug, Clone)]
pub struct Mixer {
    config: JoystickConfig,
    hat_up_down: i32,
    hat_left_right: i32,
    /// PWM the `ButtonAxis0` / `ButtonAxis1` actions last set; `None` until the first press.
    custom: [Option<i32>; 2],
    /// Per slot: the button it watched and whether it was pressed at the last tick.
    slots: Vec<Option<(u32, bool)>>,
}

impl Mixer {
    pub fn new(config: JoystickConfig) -> Self {
        Self {
            config: config.normalized(),
            hat_up_down: HAT_MID,
            hat_left_right: HAT_MID,
            custom: [None, None],
            slots: vec![None; BUTTON_SLOTS],
        }
    }

    pub fn config(&self) -> &JoystickConfig {
        &self.config
    }

    /// Applies an edited profile live. The hat integrators and button-axis values are kept; the
    /// edge memory of a slot whose button changed starts over (no phantom press).
    pub fn set_config(&mut self, config: JoystickConfig) {
        self.config = config.normalized();
    }

    /// Forgets which buttons were held: the next tick only records them. Call it when input
    /// resumes after a gap, so a button held through the gap does not fire.
    pub fn reseed_buttons(&mut self) {
        self.slots.iter_mut().for_each(|slot| *slot = None);
    }

    /// One 50 ms step.
    pub fn tick(&mut self, snapshot: &InputSnapshot, ranges: &RcRanges) -> MixerOutput {
        self.integrate_hat(snapshot.pov);

        let mut picks = [Picked::NotControlled; CHANNELS];
        for (index, pick) in picks.iter_mut().enumerate() {
            let channel = &self.config.channels[index];
            *pick = self.pick(
                index,
                snapshot,
                rc_range(ranges, index),
                channel.reverse,
                channel.expo,
            );
        }
        if self.config.elevons && !self.config.manual_control {
            self.mix_elevons(snapshot, ranges, &mut picks);
        }

        let mut pending = false;
        let mut rc = [NOT_CONTROLLED; CHANNELS];
        for (value, pick) in rc.iter_mut().zip(picks) {
            *value = match pick {
                Picked::NotControlled => NOT_CONTROLLED,
                Picked::Pending => {
                    pending = true;
                    NOT_CONTROLLED
                }
                Picked::Release => RELEASE_RAW,
                // 0 would mean "release" or "not controlled", and 65534/65535 are protocol
                // markers: a real pulse never uses them.
                Picked::Pwm(pwm) => pwm.clamp(1, i32::from(u16::MAX) - 2) as u16,
            };
        }

        let manual = if self.config.manual_control {
            self.manual_frame(snapshot)
        } else {
            ManualControl::INVALID
        };
        let events = self.button_events(snapshot);
        MixerOutput {
            rc,
            manual,
            events,
            pending,
        }
    }

    /// Legacy: any POV direction moves the integrators by 500 per tick; they stay on 0..65535.
    fn integrate_hat(&mut self, (x, y): (i8, i8)) {
        self.hat_up_down = (self.hat_up_down + HAT_STEP * i32::from(y.signum())).clamp(0, 65_535);
        self.hat_left_right =
            (self.hat_left_right + HAT_STEP * i32::from(x.signum())).clamp(0, 65_535);
    }

    /// Legacy `pickchannel`. `(min, max, trim)` is the range the value is mapped onto.
    fn pick(
        &self,
        index: usize,
        snapshot: &InputSnapshot,
        (min, max, mut trim): (i32, i32, i32),
        reverse: bool,
        expo_percent: i32,
    ) -> Picked {
        if index == 2 {
            trim = (min + max) / 2;
        }
        let range = (max - min).abs();
        // Position as the legacy 0..65535 scale or, for a device axis, directly as -500..500.
        let scaled = |working: i32| map(f64::from(working), 0.0, SCALE, -500.0, 500.0).trunc();
        let input = match self.config.channels[index].source {
            AxisSource::None => return Picked::NotControlled,
            AxisSource::Pass => return Picked::Pwm(trim.clamp(min, max)),
            AxisSource::Release => return Picked::Release,
            AxisSource::Axis { code } => match snapshot.axes.get(&code) {
                Some(value) => (f64::from(value.clamp(-1.0, 1.0)) * 500.0).round(),
                None => return Picked::Pending,
            },
            AxisSource::HatUpDown => scaled(self.hat_up_down),
            AxisSource::HatLeftRight => scaled(self.hat_left_right),
            AxisSource::ButtonAxis0 | AxisSource::ButtonAxis1 => {
                let which =
                    usize::from(self.config.channels[index].source == AxisSource::ButtonAxis1);
                match self.custom[which] {
                    // Not pressed or released yet: the middle of the scale.
                    None => scaled(HAT_MID),
                    Some(pwm) if range > 0 => {
                        let working =
                            ((pwm - min) as f32 / range as f32 * 65_535.0).clamp(0.0, 65_535.0);
                        scaled(working as i32)
                    }
                    Some(_) => scaled(HAT_MID),
                }
            }
        };
        let input = if reverse { -input } else { input };
        let pwm = expo(
            input,
            f64::from(expo_percent),
            f64::from(min),
            f64::from(max),
            f64::from(trim),
        )
        .trunc() as i32;
        Picked::Pwm(pwm.max(min).min(max))
    }

    /// Legacy elevon mix of channels 1 (roll) and 2 (pitch). Each channel's own `reverse` flips
    /// its mix; a channel that is not controlled stays so.
    fn mix_elevons(
        &self,
        snapshot: &InputSnapshot,
        ranges: &RcRanges,
        picks: &mut [Picked; CHANNELS],
    ) {
        let raw = |index: usize| {
            self.pick(
                index,
                snapshot,
                rc_range(ranges, index),
                false,
                self.config.channels[index].expo,
            )
        };
        let (roll, pitch) = (raw(0), raw(1));
        for index in 0..2 {
            if self.config.channels[index].source == AxisSource::None {
                continue;
            }
            // A source that is "none" counts as centred, like legacy; one that is pending or
            // released cannot be mixed, so the channel follows it.
            let value = |picked: Picked| match picked {
                Picked::Pwm(v) => Ok(v),
                Picked::NotControlled => Ok(ELEVON_CENTRE),
                other => Err(other),
            };
            picks[index] = match (value(roll), value(pitch)) {
                (Ok(roll), Ok(pitch)) => {
                    let sign = if self.config.channels[index].reverse {
                        -1
                    } else {
                        1
                    };
                    let (p, r) = (pitch - ELEVON_CENTRE, roll - ELEVON_CENTRE);
                    let mixed = if index == 0 { p - r } else { p + r };
                    Picked::Pwm(sign * mixed / 2 + ELEVON_CENTRE)
                }
                (Err(first), _) | (_, Err(first)) => first,
            };
        }
    }

    /// Channels 1-4 as x, y, z, r on the legacy manual-control ranges.
    fn manual_frame(&self, snapshot: &InputSnapshot) -> ManualControl {
        let axis = |index: usize| {
            let channel = &self.config.channels[index];
            match self.pick(
                index,
                snapshot,
                manual_range(index),
                channel.reverse,
                channel.expo,
            ) {
                Picked::Pwm(value) => value.clamp(-1000, 1000) as i16,
                _ => MANUAL_INVALID,
            }
        };
        let mut buttons = 0u16;
        for (slot, config) in self.config.buttons.iter().enumerate() {
            if config
                .button
                .is_some_and(|code| snapshot.buttons.contains(&code))
            {
                buttons |= 1 << slot;
            }
        }
        ManualControl {
            x: axis(0),
            y: axis(1),
            z: axis(2),
            r: axis(3),
            buttons,
        }
    }

    /// Edge detection per slot, and the button-axis values (which the mixer owns).
    fn button_events(&mut self, snapshot: &InputSnapshot) -> Vec<ButtonEvent> {
        let mut events = Vec::new();
        for slot in 0..BUTTON_SLOTS {
            let config = &self.config.buttons[slot];
            let Some(code) = config.button else {
                self.slots[slot] = None;
                continue;
            };
            let now = snapshot.buttons.contains(&code);
            let before = self.slots[slot];
            self.slots[slot] = Some((code, now));
            // First sight of this button in this slot: only remember it.
            let Some((watched, was)) = before else {
                continue;
            };
            if watched != code || was == now {
                continue;
            }
            if !now && !config.action.acts_on_release() {
                continue;
            }
            match config.action {
                ButtonAction::ButtonAxis0 { min, max } => {
                    self.custom[0] = Some((if now { max } else { min }) as i32);
                }
                ButtonAction::ButtonAxis1 { min, max } => {
                    self.custom[1] = Some((if now { max } else { min }) as i32);
                }
                _ => {}
            }
            events.push(ButtonEvent {
                slot,
                pressed: now,
                action: config.action.clone(),
            });
        }
        events
    }
}

fn rc_range(ranges: &RcRanges, index: usize) -> (i32, i32, i32) {
    ranges.get(index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ButtonConfig, ChannelConfig};

    const ROLL: u32 = 10;
    const PITCH: u32 = 11;
    const THROTTLE: u32 = 12;

    fn channel(source: AxisSource) -> ChannelConfig {
        ChannelConfig {
            source,
            reverse: false,
            expo: 0,
        }
    }

    fn config_with(channels: &[(usize, ChannelConfig)]) -> JoystickConfig {
        let mut config = JoystickConfig::default();
        for (index, channel) in channels {
            config.channels[*index] = *channel;
        }
        config
    }

    fn snapshot(axes: &[(u32, f32)]) -> InputSnapshot {
        InputSnapshot {
            axes: axes.iter().copied().collect(),
            ..InputSnapshot::default()
        }
    }

    fn ch1(config: JoystickConfig, axes: &[(u32, f32)]) -> u16 {
        Mixer::new(config)
            .tick(&snapshot(axes), &RcRanges::default())
            .rc[0]
    }

    fn roll(expo_percent: i32, reverse: bool) -> JoystickConfig {
        config_with(&[(
            0,
            ChannelConfig {
                source: AxisSource::Axis { code: ROLL },
                reverse,
                expo: expo_percent,
            },
        )])
    }

    #[test]
    fn linear_axis_maps_to_trim_and_the_range_ends() {
        assert_eq!(ch1(roll(0, false), &[(ROLL, 0.0)]), 1500);
        assert_eq!(ch1(roll(0, false), &[(ROLL, 1.0)]), 2000);
        assert_eq!(ch1(roll(0, false), &[(ROLL, -1.0)]), 1000);
        assert_eq!(ch1(roll(0, false), &[(ROLL, 0.5)]), 1750);
        assert_eq!(ch1(roll(0, false), &[(ROLL, -0.25)]), 1375);
    }

    #[test]
    fn reverse_flips_the_axis() {
        assert_eq!(ch1(roll(0, true), &[(ROLL, 0.5)]), 1250);
        assert_eq!(ch1(roll(0, true), &[(ROLL, 1.0)]), 1000);
        assert_eq!(ch1(roll(0, true), &[(ROLL, -1.0)]), 2000);
    }

    #[test]
    fn expo_pulls_the_middle_toward_trim_but_keeps_the_ends() {
        // Input 250 (half deflection): linear 1750; expo 100 takes 250 off -> 1500.
        assert_eq!(ch1(roll(100, false), &[(ROLL, 0.5)]), 1500);
        // Expo 50: 1750 - 125.
        assert_eq!(ch1(roll(50, false), &[(ROLL, 0.5)]), 1625);
        // Input 400 is past the tent peak: factor = 250 - (400 - 250) = 100 -> 1900 - 100.
        assert_eq!(ch1(roll(100, false), &[(ROLL, 0.8)]), 1800);
        // The ends and the centre do not move.
        assert_eq!(ch1(roll(100, false), &[(ROLL, 1.0)]), 2000);
        assert_eq!(ch1(roll(100, false), &[(ROLL, -1.0)]), 1000);
        assert_eq!(ch1(roll(100, false), &[(ROLL, 0.0)]), 1500);
    }

    #[test]
    fn expo_is_mirrored_on_the_negative_side() {
        assert_eq!(ch1(roll(100, false), &[(ROLL, -0.5)]), 1500);
        assert_eq!(ch1(roll(50, false), &[(ROLL, -0.5)]), 1375);
        // Input -400: linear 1100, factor = -250 - (-400 + 250) = -100 -> 1100 + 100.
        assert_eq!(ch1(roll(100, false), &[(ROLL, -0.8)]), 1200);
    }

    #[test]
    fn expo_function_matches_hand_computed_values() {
        assert_eq!(expo(250.0, 100.0, 1000.0, 2000.0, 1500.0), 1500.0);
        assert_eq!(expo(500.0, 100.0, 1000.0, 2000.0, 1500.0), 2000.0);
        assert_eq!(expo(-500.0, 100.0, 1000.0, 2000.0, 1500.0), 1000.0);
        // Negative expo pushes outward (the same formula with the opposite sign).
        assert_eq!(expo(250.0, -100.0, 1000.0, 2000.0, 1500.0), 2000.0);
    }

    #[test]
    fn vehicle_ranges_and_trim_are_used() {
        let mut ranges = RcRanges::default();
        ranges.set(1, 1000, 2000, 1200);
        ranges.set(3, 1100, 1900, 1100);
        let config = config_with(&[
            (0, channel(AxisSource::Axis { code: ROLL })),
            (2, channel(AxisSource::Axis { code: THROTTLE })),
        ]);
        let mut mixer = Mixer::new(config);
        // Channel 1 with an off-centre trim: centred stick = trim, full left = min.
        let out = mixer.tick(&snapshot(&[(ROLL, 0.0), (THROTTLE, 0.0)]), &ranges);
        assert_eq!(out.rc[0], 1200);
        assert_eq!(out.rc[2], 1500, "channel 3 trim is (min + max) / 2");
        let out = mixer.tick(&snapshot(&[(ROLL, -1.0), (THROTTLE, -1.0)]), &ranges);
        assert_eq!((out.rc[0], out.rc[2]), (1000, 1100));
        let out = mixer.tick(&snapshot(&[(ROLL, 1.0), (THROTTLE, 1.0)]), &ranges);
        assert_eq!((out.rc[0], out.rc[2]), (2000, 1900));
        // Half stick on a 1100..1900 channel: linear 1500 + 200.
        let out = mixer.tick(&snapshot(&[(ROLL, 0.0), (THROTTLE, 0.5)]), &ranges);
        assert_eq!(out.rc[2], 1700);
    }

    #[test]
    fn pass_is_exactly_the_trim_and_release_is_uint16_max() {
        let mut ranges = RcRanges::default();
        ranges.set(5, 1000, 2000, 1200);
        let config = config_with(&[
            (4, channel(AxisSource::Pass)),
            (5, channel(AxisSource::Release)),
        ]);
        let out = Mixer::new(config).tick(&InputSnapshot::default(), &ranges);
        assert_eq!(out.rc[4], 1200);
        assert_eq!(out.rc[5], RELEASE_RAW);
        assert_eq!(out.rc[0], NOT_CONTROLLED);
        assert!(!out.pending);
    }

    #[test]
    fn unmapped_channels_go_out_as_ignore_not_zero() {
        let out = Mixer::new(JoystickConfig::default())
            .tick(&InputSnapshot::default(), &RcRanges::default());
        assert!(out.rc.iter().all(|v| *v == NOT_CONTROLLED));
        let wire = override_wire(&out.rc);
        assert!(wire[..8].iter().all(|v| *v == 65_535));
        assert!(wire[8..].iter().all(|v| *v == 0));
        // A real value is untouched.
        let mut rc = out.rc;
        rc[0] = 1500;
        rc[9] = 1700;
        let wire = override_wire(&rc);
        assert_eq!((wire[0], wire[9]), (1500, 1700));
    }

    #[test]
    fn an_axis_that_never_reported_is_not_controlled() {
        let config = config_with(&[(2, channel(AxisSource::Axis { code: THROTTLE }))]);
        let mut mixer = Mixer::new(config);
        let out = mixer.tick(&InputSnapshot::default(), &RcRanges::default());
        assert_eq!(out.rc[2], NOT_CONTROLLED);
        assert!(out.pending);
        let out = mixer.tick(&snapshot(&[(THROTTLE, -1.0)]), &RcRanges::default());
        assert_eq!(out.rc[2], 1000);
        assert!(!out.pending);
    }

    #[test]
    fn out_of_range_axis_values_are_clamped() {
        assert_eq!(ch1(roll(0, false), &[(ROLL, 3.0)]), 2000);
        assert_eq!(ch1(roll(0, false), &[(ROLL, -3.0)]), 1000);
    }

    fn elevon_config(reverse1: bool, reverse2: bool) -> JoystickConfig {
        let mut config = config_with(&[
            (
                0,
                ChannelConfig {
                    source: AxisSource::Axis { code: ROLL },
                    reverse: reverse1,
                    expo: 0,
                },
            ),
            (
                1,
                ChannelConfig {
                    source: AxisSource::Axis { code: PITCH },
                    reverse: reverse2,
                    expo: 0,
                },
            ),
        ]);
        config.elevons = true;
        config
    }

    #[test]
    fn elevons_mix_roll_and_pitch() {
        // roll 0.5 -> 1750, pitch 1.0 -> 2000.
        // ch1 = ((2000-1500) - (1750-1500)) / 2 + 1500 = 1625
        // ch2 = ((2000-1500) + (1750-1500)) / 2 + 1500 = 1875
        let mut mixer = Mixer::new(elevon_config(false, false));
        let out = mixer.tick(
            &snapshot(&[(ROLL, 0.5), (PITCH, 1.0)]),
            &RcRanges::default(),
        );
        assert_eq!((out.rc[0], out.rc[1]), (1625, 1875));
        // Pure roll: the two elevons move opposite ways.
        let out = mixer.tick(
            &snapshot(&[(ROLL, 1.0), (PITCH, 0.0)]),
            &RcRanges::default(),
        );
        assert_eq!((out.rc[0], out.rc[1]), (1250, 1750));
        // Centred sticks: 1500.
        let out = mixer.tick(
            &snapshot(&[(ROLL, 0.0), (PITCH, 0.0)]),
            &RcRanges::default(),
        );
        assert_eq!((out.rc[0], out.rc[1]), (1500, 1500));
    }

    #[test]
    fn elevon_reverse_flips_the_mix_of_that_channel() {
        let mut mixer = Mixer::new(elevon_config(true, false));
        let out = mixer.tick(
            &snapshot(&[(ROLL, 0.5), (PITCH, 1.0)]),
            &RcRanges::default(),
        );
        // ch1 reversed: -(500 - 250) / 2 + 1500 = 1375; ch2 unchanged.
        assert_eq!((out.rc[0], out.rc[1]), (1375, 1875));
    }

    #[test]
    fn elevons_wait_for_both_axes() {
        let mut mixer = Mixer::new(elevon_config(false, false));
        let out = mixer.tick(&snapshot(&[(ROLL, 0.5)]), &RcRanges::default());
        assert_eq!((out.rc[0], out.rc[1]), (NOT_CONTROLLED, NOT_CONTROLLED));
        assert!(out.pending);
    }

    fn hat_config() -> JoystickConfig {
        config_with(&[
            (0, channel(AxisSource::HatUpDown)),
            (1, channel(AxisSource::HatLeftRight)),
        ])
    }

    fn pov(x: i8, y: i8) -> InputSnapshot {
        InputSnapshot {
            pov: (x, y),
            ..InputSnapshot::default()
        }
    }

    #[test]
    fn hat_integrates_500_per_tick_from_the_middle() {
        let mut mixer = Mixer::new(hat_config());
        let ranges = RcRanges::default();
        // Resting: 32767 on the 0..65535 scale -> input 0 -> trim.
        let out = mixer.tick(&pov(0, 0), &ranges);
        assert_eq!((out.rc[0], out.rc[1]), (1500, 1500));
        // One tick up: 33267 -> 507.6 - 500 = 7.6 -> input 7 -> 1507.
        let out = mixer.tick(&pov(0, 1), &ranges);
        assert_eq!(out.rc[0], 1507);
        // Three ticks up in total: 34267 -> 22.88 -> 1522.
        mixer.tick(&pov(0, 1), &ranges);
        let out = mixer.tick(&pov(0, 1), &ranges);
        assert_eq!(out.rc[0], 1522);
        // Releasing the hat holds the value (it is an integrator).
        let out = mixer.tick(&pov(0, 0), &ranges);
        assert_eq!(out.rc[0], 1522);
        // Left/right is independent, and down brings it back below.
        let out = mixer.tick(&pov(-1, -1), &ranges);
        // Left one step: 32267 -> -7.6 -> input -7 -> 1493; down one step from 34267: 1515.
        assert_eq!((out.rc[0], out.rc[1]), (1515, 1493));
    }

    #[test]
    fn hat_saturates_at_the_ends() {
        let mut mixer = Mixer::new(hat_config());
        let ranges = RcRanges::default();
        let mut out = mixer.tick(&pov(1, 1), &ranges);
        for _ in 0..200 {
            out = mixer.tick(&pov(1, 1), &ranges);
        }
        assert_eq!((out.rc[0], out.rc[1]), (2000, 2000));
        for _ in 0..400 {
            out = mixer.tick(&pov(-1, -1), &ranges);
        }
        assert_eq!((out.rc[0], out.rc[1]), (1000, 1000));
    }

    fn button(code: u32, action: ButtonAction) -> ButtonConfig {
        ButtonConfig {
            button: Some(code),
            action,
        }
    }

    fn held(codes: &[u32]) -> InputSnapshot {
        InputSnapshot {
            buttons: codes.iter().copied().collect(),
            ..InputSnapshot::default()
        }
    }

    #[test]
    fn a_held_button_fires_once() {
        let mut config = JoystickConfig::default();
        config.buttons[0] = button(7, ButtonAction::Arm);
        let mut mixer = Mixer::new(config);
        let ranges = RcRanges::default();
        assert!(mixer.tick(&held(&[]), &ranges).events.is_empty());
        let events = mixer.tick(&held(&[7]), &ranges).events;
        assert_eq!(
            events,
            vec![ButtonEvent {
                slot: 0,
                pressed: true,
                action: ButtonAction::Arm
            }]
        );
        for _ in 0..5 {
            assert!(mixer.tick(&held(&[7]), &ranges).events.is_empty());
        }
        // Releasing an Arm button does nothing.
        assert!(mixer.tick(&held(&[]), &ranges).events.is_empty());
        // Pressing again fires again.
        assert_eq!(mixer.tick(&held(&[7]), &ranges).events.len(), 1);
    }

    #[test]
    fn a_button_already_held_at_the_start_does_not_fire() {
        let mut config = JoystickConfig::default();
        config.buttons[0] = button(7, ButtonAction::Arm);
        let mut mixer = Mixer::new(config);
        let ranges = RcRanges::default();
        assert!(mixer.tick(&held(&[7]), &ranges).events.is_empty());
        assert!(mixer.tick(&held(&[7]), &ranges).events.is_empty());
        // Same after a gap: reseeding swallows a button held through it.
        mixer.tick(&held(&[]), &ranges);
        mixer.reseed_buttons();
        assert!(mixer.tick(&held(&[7]), &ranges).events.is_empty());
    }

    #[test]
    fn set_relay_acts_on_press_and_release() {
        let mut config = JoystickConfig::default();
        config.buttons[3] = button(2, ButtonAction::SetRelay { relay: 1.0 });
        let mut mixer = Mixer::new(config);
        let ranges = RcRanges::default();
        mixer.tick(&held(&[]), &ranges);
        let down = mixer.tick(&held(&[2]), &ranges).events;
        let up = mixer.tick(&held(&[]), &ranges).events;
        assert_eq!((down.len(), down[0].pressed, down[0].slot), (1, true, 3));
        assert_eq!((up.len(), up[0].pressed), (1, false));
    }

    #[test]
    fn two_slots_on_one_button_both_fire() {
        let mut config = JoystickConfig::default();
        config.buttons[0] = button(1, ButtonAction::Arm);
        config.buttons[1] = button(1, ButtonAction::Disarm);
        let mut mixer = Mixer::new(config);
        let ranges = RcRanges::default();
        mixer.tick(&held(&[]), &ranges);
        assert_eq!(mixer.tick(&held(&[1]), &ranges).events.len(), 2);
    }

    #[test]
    fn unassigned_slots_never_fire() {
        let mut mixer = Mixer::new(JoystickConfig::default());
        let ranges = RcRanges::default();
        mixer.tick(&held(&[]), &ranges);
        assert!(mixer.tick(&held(&[0, 1, 2]), &ranges).events.is_empty());
    }

    #[test]
    fn reassigning_a_slot_does_not_fire_for_the_new_button() {
        let mut config = JoystickConfig::default();
        config.buttons[0] = button(1, ButtonAction::Arm);
        let mut mixer = Mixer::new(config.clone());
        let ranges = RcRanges::default();
        mixer.tick(&held(&[]), &ranges);
        config.buttons[0] = button(2, ButtonAction::Arm);
        mixer.set_config(config);
        // Button 2 is already down when the slot starts watching it.
        assert!(mixer.tick(&held(&[2]), &ranges).events.is_empty());
    }

    #[test]
    fn button_axes_move_between_min_and_max_and_start_in_the_middle() {
        let mut config = config_with(&[(5, channel(AxisSource::ButtonAxis0))]);
        config.buttons[0] = button(
            4,
            ButtonAction::ButtonAxis0 {
                min: 1000.0,
                max: 2000.0,
            },
        );
        let mut mixer = Mixer::new(config);
        let ranges = RcRanges::default();
        // Before any press: the middle (trim), not the maximum.
        assert_eq!(mixer.tick(&held(&[]), &ranges).rc[5], 1500);
        // The press is seen at the end of this tick; the channel follows on the next one
        // (legacy order: channels first, then buttons).
        let out = mixer.tick(&held(&[4]), &ranges);
        assert_eq!(out.rc[5], 1500);
        assert_eq!(out.events.len(), 1);
        assert_eq!(mixer.tick(&held(&[4]), &ranges).rc[5], 2000);
        let out = mixer.tick(&held(&[]), &ranges);
        assert_eq!(out.rc[5], 2000);
        assert_eq!(out.events.len(), 1, "a button axis also acts on release");
        assert_eq!(mixer.tick(&held(&[]), &ranges).rc[5], 1000);
    }

    #[test]
    fn button_axis_1_uses_its_own_value_and_the_channel_range() {
        let mut ranges = RcRanges::default();
        ranges.set(9, 1100, 1900, 1500);
        let mut config = config_with(&[(8, channel(AxisSource::ButtonAxis1))]);
        config.buttons[2] = button(
            9,
            ButtonAction::ButtonAxis1 {
                min: 1100.0,
                max: 1900.0,
            },
        );
        let mut mixer = Mixer::new(config);
        mixer.tick(&held(&[]), &ranges);
        mixer.tick(&held(&[9]), &ranges);
        assert_eq!(mixer.tick(&held(&[9]), &ranges).rc[8], 1900);
        mixer.tick(&held(&[]), &ranges);
        assert_eq!(mixer.tick(&held(&[]), &ranges).rc[8], 1100);
    }

    #[test]
    fn manual_control_scales_channels_1_to_4() {
        let mut config = config_with(&[
            (0, channel(AxisSource::Axis { code: ROLL })),
            (1, channel(AxisSource::Axis { code: PITCH })),
            (2, channel(AxisSource::Axis { code: THROTTLE })),
        ]);
        config.manual_control = true;
        config.buttons[0] = button(3, ButtonAction::Arm);
        config.buttons[2] = button(5, ButtonAction::Arm);
        let mut mixer = Mixer::new(config);
        let mut snap = snapshot(&[(ROLL, 0.5), (PITCH, -1.0), (THROTTLE, 0.5)]);
        snap.buttons = [3, 5].into_iter().collect();
        let out = mixer.tick(&snap, &RcRanges::default());
        // x: 0.5 of -1000..1000 = 500, y: -1000, z on 0..1000 with trim 500: 0.5 -> 750.
        assert_eq!(
            (out.manual.x, out.manual.y, out.manual.z),
            (500, -1000, 750)
        );
        // Channel 4 has no source: invalid, never zero.
        assert_eq!(out.manual.r, MANUAL_INVALID);
        assert_eq!(out.manual.buttons, 0b101);
        // Throttle at the bottom is 0, at the top 1000, centred 500.
        let low = mixer.tick(
            &snapshot(&[(ROLL, 0.0), (PITCH, 0.0), (THROTTLE, -1.0)]),
            &RcRanges::default(),
        );
        assert_eq!((low.manual.x, low.manual.z), (0, 0));
        let high = mixer.tick(
            &snapshot(&[(ROLL, 0.0), (PITCH, 0.0), (THROTTLE, 1.0)]),
            &RcRanges::default(),
        );
        assert_eq!(high.manual.z, 1000);
        let mid = mixer.tick(
            &snapshot(&[(ROLL, 0.0), (PITCH, 0.0), (THROTTLE, 0.0)]),
            &RcRanges::default(),
        );
        assert_eq!(mid.manual.z, 500);
    }

    #[test]
    fn manual_control_waits_for_axes_and_is_invalid_when_off() {
        let mut config = config_with(&[(0, channel(AxisSource::Axis { code: ROLL }))]);
        config.manual_control = true;
        let out = Mixer::new(config.clone()).tick(&InputSnapshot::default(), &RcRanges::default());
        assert_eq!(out.manual, ManualControl::INVALID);
        config.manual_control = false;
        let out = Mixer::new(config).tick(&snapshot(&[(ROLL, 1.0)]), &RcRanges::default());
        assert_eq!(out.manual, ManualControl::INVALID);
    }

    #[test]
    fn manual_control_reverse_and_expo_use_the_manual_range() {
        let mut config = config_with(&[(
            0,
            ChannelConfig {
                source: AxisSource::Axis { code: ROLL },
                reverse: true,
                expo: 0,
            },
        )]);
        config.manual_control = true;
        let out = Mixer::new(config).tick(&snapshot(&[(ROLL, 0.5)]), &RcRanges::default());
        assert_eq!(out.manual.x, -500);
    }
}
