//! What a joystick reports at one instant, and what the vehicle's RC parameters say about the
//! range of each channel. The mixer turns the first into PWM values using the second.
use std::collections::{BTreeMap, BTreeSet};

use crate::config::CHANNELS;

/// One reading of a device. Only axes that have reported at least once are present: the
/// operating system gives no initial value, and a missing axis must not be mistaken for a
/// centred stick (a centred throttle would be a climb).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InputSnapshot {
    /// Raw axis code -> position, -1.0 to 1.0.
    pub axes: BTreeMap<u32, f32>,
    /// Raw codes of the pressed buttons.
    pub buttons: BTreeSet<u32>,
    /// POV hat `(x, y)`: x is +1 to the right, y is +1 **up**; each -1, 0 or 1.
    pub pov: (i8, i8),
}

/// `RCn_MIN`, `RCn_TRIM` and `RCn_MAX` for the 18 channels, in microseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RcRanges {
    /// `(min, max, trim)` per channel.
    ranges: [(i32, i32, i32); CHANNELS],
}

pub const DEFAULT_MIN: i32 = 1000;
pub const DEFAULT_TRIM: i32 = 1500;
pub const DEFAULT_MAX: i32 = 2000;

impl Default for RcRanges {
    fn default() -> Self {
        Self {
            ranges: [(DEFAULT_MIN, DEFAULT_MAX, DEFAULT_TRIM); CHANNELS],
        }
    }
}

impl RcRanges {
    /// Sets one channel (1-based). A range the vehicle could not really have (not `0 < min <
    /// max`, or beyond what a PWM value can carry) is refused and the channel keeps the
    /// defaults, so a bad parameter never becomes a bad output. A trim outside the range is
    /// pulled into it. Returns whether the values were accepted.
    pub fn set(&mut self, channel: usize, min: i32, max: i32, trim: i32) -> bool {
        if !(1..=CHANNELS).contains(&channel) {
            return false;
        }
        let valid = min > 0 && min < max && max < i32::from(u16::MAX - 1);
        self.ranges[channel - 1] = if valid {
            (min, max, trim.clamp(min, max))
        } else {
            (DEFAULT_MIN, DEFAULT_MAX, DEFAULT_TRIM)
        };
        valid
    }

    /// `(min, max, trim)` of a channel (1-based); the defaults for a channel out of range.
    pub fn get(&self, channel: usize) -> (i32, i32, i32) {
        channel
            .checked_sub(1)
            .and_then(|i| self.ranges.get(i))
            .copied()
            .unwrap_or((DEFAULT_MIN, DEFAULT_MAX, DEFAULT_TRIM))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_1000_1500_2000() {
        assert_eq!(RcRanges::default().get(1), (1000, 2000, 1500));
        assert_eq!(RcRanges::default().get(18), (1000, 2000, 1500));
        assert_eq!(RcRanges::default().get(0), (1000, 2000, 1500));
    }

    #[test]
    fn a_vehicle_range_is_kept_and_the_trim_pulled_inside() {
        let mut ranges = RcRanges::default();
        assert!(ranges.set(3, 1100, 1900, 1100));
        assert_eq!(ranges.get(3), (1100, 1900, 1100));
        assert!(ranges.set(1, 1100, 1900, 5000));
        assert_eq!(ranges.get(1), (1100, 1900, 1900));
    }

    #[test]
    fn nonsense_ranges_fall_back_to_the_defaults() {
        let mut ranges = RcRanges::default();
        assert!(ranges.set(1, 1200, 1800, 1500));
        assert!(!ranges.set(1, 0, 2000, 1500));
        assert_eq!(ranges.get(1), (1000, 2000, 1500));
        assert!(!ranges.set(2, 2000, 1000, 1500));
        assert!(!ranges.set(2, 1000, 70_000, 1500));
        assert!(!ranges.set(19, 1000, 2000, 1500));
        assert_eq!(ranges.get(2), (1000, 2000, 1500));
    }
}
