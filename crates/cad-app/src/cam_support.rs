//! Auxiliary axes for the symmetric side guides and bottom support of a rotating tube.

use crate::cam_analysis::TubeSection;
use serde::{Deserialize, Serialize};

pub const AXIS_WORDS: [char; 5] = ['B', 'C', 'U', 'V', 'W'];
pub const ANGLE_STEP: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SupportConfig {
    pub enabled: bool,
    pub side_axis: char,
    pub bottom_axis: char,
}

impl Default for SupportConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            side_axis: 'U',
            bottom_axis: 'W',
        }
    }
}

impl SupportConfig {
    pub fn validation_error(self) -> Option<&'static str> {
        (self.enabled
            && (self.side_axis == self.bottom_axis
                || !AXIS_WORDS.contains(&self.side_axis)
                || !AXIS_WORDS.contains(&self.bottom_axis)))
        .then_some("托架需要两个不同的轴字母（B、C、U、V、W）")
    }
}

pub struct SupportAxes {
    config: SupportConfig,
    flat_half_y: f64,
    flat_half_z: f64,
    radius: f64,
    allowance: f64,
    decimals: usize,
}

impl SupportAxes {
    pub fn new(config: SupportConfig, section: &TubeSection, decimals: usize) -> Self {
        let radius = section.corner_radius();
        let flat_half_y = section.half_y() - radius;
        let flat_half_z = section.half_z() - radius;
        let decimals = decimals.min(9);
        let angle_resolution = 10.0_f64.powi(-(decimals as i32));
        // Bound the projection missed by linear interpolation, including rounding of A.
        let span = (ANGLE_STEP + angle_resolution).to_radians();
        let allowance = flat_half_y.hypot(flat_half_z) * span.powi(2) / 8.0;
        Self {
            config,
            flat_half_y,
            flat_half_z,
            radius,
            allowance,
            decimals,
        }
    }

    pub fn append_words(&self, line: &mut String, a_word: &str) {
        use std::fmt::Write;

        let angle = a_word
            .parse::<f64>()
            .expect("formatted A coordinate is numeric");
        let (s, c) = angle.rem_euclid(360.0).to_radians().sin_cos();
        let side = self.flat_half_y * c.abs() + self.flat_half_z * s.abs() + self.radius;
        let down = self.flat_half_y * s.abs() + self.flat_half_z * c.abs() + self.radius;
        let scale = 10.0_f64.powi(self.decimals as i32);
        let outward = |distance: f64| ((distance + self.allowance) * scale).ceil() / scale;
        let side = crate::gcode::format_number(outward(side), self.decimals);
        let bottom = crate::gcode::format_number(-outward(down), self.decimals);
        let _ = write!(
            line,
            " {}{side} {}{bottom}",
            self.config.side_axis, self.config.bottom_axis
        );
    }
}
