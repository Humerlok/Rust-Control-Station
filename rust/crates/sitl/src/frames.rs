//! The copter frames the simulator offers: the SITL `-M` name, the motor layout SITL simulates
//! (for the frame picker diagram) and the default parameter files `sim_vehicle.py` stacks for it.
use serde::Serialize;

/// Groups shown in the frame picker, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameGroup {
    Quad,
    Hexa,
    Y6,
    Octa,
    /// Octa-quad: four arms with two coaxial motors each (X8).
    OctaQuad,
}

/// One motor of a SITL frame template (`SIM_Frame.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameMotor {
    /// Output number, 1-based (`MOT_1` is servo output 1).
    pub number: u8,
    /// Arm angle in degrees, clockwise from the nose.
    pub angle_deg: f32,
    /// Counter-clockwise propeller (seen from above).
    pub ccw: bool,
    /// Position in the motor test order (A = 1, B = 2...).
    pub test_order: u8,
    /// Lower motor of a coaxial pair (drawn inside the upper one).
    pub lower: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    /// The name SITL takes in `-M` / `--model`.
    pub name: &'static str,
    pub label: &'static str,
    pub group: FrameGroup,
    pub description: &'static str,
    pub motors: Vec<FrameMotor>,
    /// Default parameter files, in the order they are applied (later files win).
    pub default_params: Vec<&'static str>,
}

impl Frame {
    pub fn motor_count(&self) -> usize {
        self.motors.len()
    }
}

/// `(number, angle, ccw, test order)` straight from `SIM_Frame.cpp`.
type Raw = (u8, f32, bool, u8);
const CW: bool = false;
const CCW: bool = true;

const QUAD_PLUS: &[Raw] = &[
    (1, 90.0, CCW, 2),
    (2, -90.0, CCW, 4),
    (3, 0.0, CW, 1),
    (4, 180.0, CW, 3),
];
const QUAD_X: &[Raw] = &[
    (1, 45.0, CCW, 1),
    (2, -135.0, CCW, 3),
    (3, -45.0, CW, 4),
    (4, 135.0, CW, 2),
];
const QUAD_BFX: &[Raw] = &[
    (1, 135.0, CW, 2),
    (2, 45.0, CCW, 1),
    (3, -135.0, CCW, 3),
    (4, -45.0, CW, 4),
];
const QUAD_DJIX: &[Raw] = &[
    (1, 45.0, CCW, 1),
    (2, -45.0, CW, 4),
    (3, -135.0, CCW, 3),
    (4, 135.0, CW, 2),
];
const QUAD_CWX: &[Raw] = &[
    (1, 45.0, CCW, 1),
    (2, 135.0, CW, 2),
    (3, -135.0, CCW, 3),
    (4, -45.0, CW, 4),
];
const HEXA: &[Raw] = &[
    (1, 0.0, CW, 1),
    (2, 180.0, CCW, 4),
    (3, -120.0, CW, 5),
    (4, 60.0, CCW, 2),
    (5, -60.0, CCW, 6),
    (6, 120.0, CW, 3),
];
const HEXA_X: &[Raw] = &[
    (1, 90.0, CW, 2),
    (2, -90.0, CCW, 5),
    (3, -30.0, CW, 6),
    (4, 150.0, CCW, 3),
    (5, 30.0, CCW, 1),
    (6, -150.0, CW, 4),
];
const HEXA_CWX: &[Raw] = &[
    (1, 30.0, CCW, 1),
    (2, 90.0, CW, 2),
    (3, 150.0, CCW, 3),
    (4, -150.0, CW, 4),
    (5, -90.0, CCW, 5),
    (6, -30.0, CW, 6),
];
const HEXA_DJI: &[Raw] = &[
    (1, 30.0, CCW, 1),
    (2, -30.0, CW, 6),
    (3, -90.0, CCW, 5),
    (4, -150.0, CW, 4),
    (5, 150.0, CCW, 3),
    (6, 90.0, CW, 2),
];
const Y6_MOTORS: &[Raw] = &[
    (1, 60.0, CCW, 2),
    (2, -60.0, CW, 5),
    (3, -60.0, CCW, 6),
    (4, 180.0, CW, 4),
    (5, 60.0, CW, 1),
    (6, 180.0, CCW, 3),
];
const OCTA: &[Raw] = &[
    (1, 0.0, CW, 1),
    (2, 180.0, CW, 5),
    (3, 45.0, CCW, 2),
    (4, 135.0, CCW, 4),
    (5, -45.0, CCW, 8),
    (6, -135.0, CCW, 6),
    (7, -90.0, CW, 7),
    (8, 90.0, CW, 3),
];
const OCTA_CWX: &[Raw] = &[
    (1, 22.5, CCW, 1),
    (2, 67.5, CW, 2),
    (3, 112.5, CCW, 3),
    (4, 157.5, CW, 4),
    (5, -157.5, CCW, 5),
    (6, -112.5, CW, 6),
    (7, -67.5, CCW, 7),
    (8, -22.5, CW, 8),
];
const OCTA_DJI: &[Raw] = &[
    (1, 22.5, CCW, 1),
    (2, -22.5, CW, 8),
    (3, -67.5, CCW, 7),
    (4, -112.5, CW, 6),
    (5, -157.5, CCW, 5),
    (6, 157.5, CW, 4),
    (7, 112.5, CCW, 3),
    (8, 67.5, CW, 2),
];
const OCTA_QUAD: &[Raw] = &[
    (1, 45.0, CCW, 1),
    (2, -45.0, CW, 7),
    (3, -135.0, CCW, 5),
    (4, 135.0, CW, 3),
    (5, -45.0, CCW, 8),
    (6, 45.0, CW, 2),
    (7, 135.0, CCW, 4),
    (8, -135.0, CW, 6),
];
const OCTA_QUAD_CWX: &[Raw] = &[
    (1, 45.0, CCW, 1),
    (2, 45.0, CW, 2),
    (3, 135.0, CW, 3),
    (4, 135.0, CCW, 4),
    (5, -135.0, CCW, 5),
    (6, -135.0, CW, 6),
    (7, -45.0, CW, 7),
    (8, -45.0, CCW, 8),
];

/// Motors from a raw template; the second motor met at an angle already used is the lower one of
/// a coaxial pair.
fn motors(raw: &[Raw]) -> Vec<FrameMotor> {
    let mut seen: Vec<f32> = Vec::new();
    raw.iter()
        .map(|&(number, angle_deg, ccw, test_order)| {
            let lower = seen.iter().any(|a| (a - angle_deg).abs() < 0.01);
            seen.push(angle_deg);
            FrameMotor {
                number,
                angle_deg,
                ccw,
                test_order,
                lower,
            }
        })
        .collect()
}

fn frame(
    name: &'static str,
    label: &'static str,
    group: FrameGroup,
    description: &'static str,
    raw: &[Raw],
    extra_params: &[&'static str],
) -> Frame {
    let mut default_params = vec!["copter.parm"];
    default_params.extend_from_slice(extra_params);
    Frame {
        name,
        label,
        group,
        description,
        motors: motors(raw),
        default_params,
    }
}

/// Every frame offered, in display order.
pub fn frames() -> Vec<Frame> {
    use FrameGroup::*;
    vec![
        frame(
            "x",
            "Quad X",
            Quad,
            "ArduPilot X, the usual quad",
            QUAD_X,
            &["copter-X.parm"],
        ),
        frame(
            "+",
            "Quad +",
            Quad,
            "Plus layout, motor 3 at the nose",
            QUAD_PLUS,
            &[],
        ),
        frame(
            "bfx",
            "Quad BF X",
            Quad,
            "Betaflight motor order",
            QUAD_BFX,
            &["copter-bfx.parm"],
        ),
        frame(
            "djix",
            "Quad DJI X",
            Quad,
            "DJI motor order",
            QUAD_DJIX,
            &["copter-djix.parm"],
        ),
        frame(
            "cwx",
            "Quad CW X",
            Quad,
            "Motors numbered clockwise",
            QUAD_CWX,
            &["copter-cwx.parm"],
        ),
        frame(
            "hexax",
            "Hexa X",
            Hexa,
            "ArduPilot hexa X",
            HEXA_X,
            &["copter-hexa.parm", "copter-X.parm"],
        ),
        frame(
            "hexa",
            "Hexa +",
            Hexa,
            "Plus layout, motor 1 at the nose",
            HEXA,
            &["copter-hexa.parm"],
        ),
        frame(
            "hexa-cwx",
            "Hexa CW X",
            Hexa,
            "Motors numbered clockwise",
            HEXA_CWX,
            &["copter-hexa.parm", "copter-hexa-cwx.parm"],
        ),
        frame(
            "hexa-dji",
            "Hexa DJI X",
            Hexa,
            "DJI motor order",
            HEXA_DJI,
            &["copter-hexa.parm", "copter-hexa-dji.parm"],
        ),
        frame(
            "y6",
            "Y6",
            Y6,
            "Three arms, two coaxial motors each",
            Y6_MOTORS,
            &["copter-y6.parm"],
        ),
        frame(
            "octa",
            "Octa +",
            Octa,
            "Plus layout, motor 1 at the nose",
            OCTA,
            &["copter-octa.parm"],
        ),
        frame(
            "octa-cwx",
            "Octa CW X",
            Octa,
            "Motors numbered clockwise",
            OCTA_CWX,
            &["copter-octa.parm", "copter-octa-cwx.parm"],
        ),
        frame(
            "octa-dji",
            "Octa DJI X",
            Octa,
            "DJI motor order",
            OCTA_DJI,
            &["copter-octa.parm", "copter-octa-dji.parm"],
        ),
        frame(
            "octa-quad",
            "Octa-quad X (coaxial X8)",
            OctaQuad,
            "Four arms, two coaxial motors each, ArduPilot order",
            OCTA_QUAD,
            &["copter-octaquad.parm"],
        ),
        frame(
            "octa-quad-cwx",
            "Octa-quad CW X (coaxial X8)",
            OctaQuad,
            "Four arms, two coaxial motors each, numbered clockwise by arm",
            OCTA_QUAD_CWX,
            &["copter-octaquad.parm", "copter-octaquad-cwx.parm"],
        ),
    ]
}

pub fn find_frame(name: &str) -> Option<Frame> {
    frames().into_iter().find(|f| f.name == name)
}

/// The text of an embedded default parameter file.
pub fn default_param_file(name: &str) -> Option<&'static str> {
    Some(match name {
        "copter.parm" => include_str!("../data/default_params/copter.parm"),
        "copter-X.parm" => include_str!("../data/default_params/copter-X.parm"),
        "copter-bfx.parm" => include_str!("../data/default_params/copter-bfx.parm"),
        "copter-djix.parm" => include_str!("../data/default_params/copter-djix.parm"),
        "copter-cwx.parm" => include_str!("../data/default_params/copter-cwx.parm"),
        "copter-hexa.parm" => include_str!("../data/default_params/copter-hexa.parm"),
        "copter-hexa-cwx.parm" => include_str!("../data/default_params/copter-hexa-cwx.parm"),
        "copter-hexa-dji.parm" => include_str!("../data/default_params/copter-hexa-dji.parm"),
        "copter-y6.parm" => include_str!("../data/default_params/copter-y6.parm"),
        "copter-octa.parm" => include_str!("../data/default_params/copter-octa.parm"),
        "copter-octa-cwx.parm" => include_str!("../data/default_params/copter-octa-cwx.parm"),
        "copter-octa-dji.parm" => include_str!("../data/default_params/copter-octa-dji.parm"),
        "copter-octaquad.parm" => include_str!("../data/default_params/copter-octaquad.parm"),
        "copter-octaquad-cwx.parm" => {
            include_str!("../data/default_params/copter-octaquad-cwx.parm")
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frame_has_its_param_files_and_unique_motor_numbers() {
        let all = frames();
        assert_eq!(all.len(), 15);
        for f in &all {
            for file in &f.default_params {
                assert!(default_param_file(file).is_some(), "{}: {file}", f.name);
            }
            let mut numbers: Vec<u8> = f.motors.iter().map(|m| m.number).collect();
            numbers.sort();
            let expected: Vec<u8> = (1..=f.motor_count() as u8).collect();
            assert_eq!(numbers, expected, "{}", f.name);
            let mut order: Vec<u8> = f.motors.iter().map(|m| m.test_order).collect();
            order.sort();
            assert_eq!(order, expected, "{} test order", f.name);
        }
        let mut names: Vec<_> = all.iter().map(|f| f.name).collect();
        names.dedup();
        assert_eq!(names.len(), all.len());
    }

    #[test]
    fn coaxial_frames_mark_the_lower_motor() {
        let octa_quad = find_frame("octa-quad").unwrap();
        assert_eq!(octa_quad.motor_count(), 8);
        assert_eq!(octa_quad.group, FrameGroup::OctaQuad);
        let lower: Vec<u8> = octa_quad
            .motors
            .iter()
            .filter(|m| m.lower)
            .map(|m| m.number)
            .collect();
        assert_eq!(lower, [5, 6, 7, 8]);
        assert!(find_frame("x").unwrap().motors.iter().all(|m| !m.lower));
        assert_eq!(
            find_frame("hexax").unwrap().default_params,
            ["copter.parm", "copter-hexa.parm", "copter-X.parm"]
        );
        assert!(find_frame("nope").is_none());
    }

    #[test]
    fn octaquad_defaults_set_the_frame_class() {
        let text = default_param_file("copter-octaquad.parm").unwrap();
        assert!(text
            .lines()
            .any(|l| l.split_whitespace().eq(["FRAME_CLASS", "4"])));
    }
}
