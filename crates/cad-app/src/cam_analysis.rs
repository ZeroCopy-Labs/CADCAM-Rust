//! First CAM analysis layer: tube sections, machining-section candidates,
//! machining intervals and the 16 circumferential tube zones.
//!
//! This module is intentionally independent from Bevy/egui. It consumes the
//! display paths and machining units already produced by `display.rs` / `cam.rs`.

use std::collections::{BTreeMap, BTreeSet};

use crate::cam::{CamModel, UnitId};
use crate::display::DisplayData;

pub const SURFACE_TOLERANCE: f64 = 0.25;
pub const JOIN_TOLERANCE: f64 = 1.0e-3;
const BOUNDARY_BINS: usize = 512;
fn default_recognition_close_tolerance() -> f64 {
    0.01
}
const ENTRY_ANGLE_TOLERANCE: f64 = 0.5_f64.to_radians();

/// The 16 circumferential zones of a square/rounded tube.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TubeZone {
    TopFace,
    TopToTopRightBoundary,
    TopRightCorner,
    TopRightToRightBoundary,
    RightFace,
    RightToBottomRightBoundary,
    BottomRightCorner,
    BottomRightToBottomBoundary,
    BottomFace,
    BottomToBottomLeftBoundary,
    BottomLeftCorner,
    BottomLeftToLeftBoundary,
    LeftFace,
    LeftToTopLeftBoundary,
    TopLeftCorner,
    TopLeftToTopBoundary,
}

impl TubeZone {
    pub const ALL: [TubeZone; 16] = [
        TubeZone::TopFace,
        TubeZone::TopToTopRightBoundary,
        TubeZone::TopRightCorner,
        TubeZone::TopRightToRightBoundary,
        TubeZone::RightFace,
        TubeZone::RightToBottomRightBoundary,
        TubeZone::BottomRightCorner,
        TubeZone::BottomRightToBottomBoundary,
        TubeZone::BottomFace,
        TubeZone::BottomToBottomLeftBoundary,
        TubeZone::BottomLeftCorner,
        TubeZone::BottomLeftToLeftBoundary,
        TubeZone::LeftFace,
        TubeZone::LeftToTopLeftBoundary,
        TubeZone::TopLeftCorner,
        TubeZone::TopLeftToTopBoundary,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TubeZone::TopFace => "上表面",
            TubeZone::TopToTopRightBoundary => "上→左上过渡",
            TubeZone::TopRightCorner => "左上圆角",
            TubeZone::TopRightToRightBoundary => "左上→左过渡",
            TubeZone::RightFace => "左表面",
            TubeZone::RightToBottomRightBoundary => "左→左下过渡",
            TubeZone::BottomRightCorner => "左下圆角",
            TubeZone::BottomRightToBottomBoundary => "左下→下过渡",
            TubeZone::BottomFace => "下表面",
            TubeZone::BottomToBottomLeftBoundary => "下→右下过渡",
            TubeZone::BottomLeftCorner => "右下圆角",
            TubeZone::BottomLeftToLeftBoundary => "右下→右过渡",
            TubeZone::LeftFace => "右表面",
            TubeZone::LeftToTopLeftBoundary => "右→右上过渡",
            TubeZone::TopLeftCorner => "右上圆角",
            TubeZone::TopLeftToTopBoundary => "右上→上过渡",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SectionSource {
    Auto,
    Manual,
}

/// A candidate automatically fitted from the drawing's machining units.
#[derive(Clone, Debug)]
pub struct TubeCandidate {
    pub center_y: f64,
    pub center_z: f64,
    pub size_y: f64,
    pub size_z: f64,
    pub radius: f64,
    pub score: f64,
}

impl TubeCandidate {
    pub fn to_section(&self, source: SectionSource) -> TubeSection {
        TubeSection {
            center_y: self.center_y,
            center_z: self.center_z,
            size_y: self.size_y,
            size_z: self.size_z,
            radius: self.radius,
            source: source,
        }
    }
}

/// The tube cross-section used as the reference for all CAM analysis.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TubeSection {
    pub center_y: f64,
    pub center_z: f64,
    pub size_y: f64,
    pub size_z: f64,
    pub radius: f64,
    pub source: SectionSource,
}

impl Default for TubeSection {
    fn default() -> Self {
        Self {
            center_y: 0.0,
            center_z: 0.0,
            size_y: 38.0,
            size_z: 25.0,
            radius: 2.0,
            source: SectionSource::Manual,
        }
    }
}

impl TubeSection {
    pub fn half_y(&self) -> f64 {
        self.size_y.max(1.0e-9) * 0.5
    }

    pub fn half_z(&self) -> f64 {
        self.size_z.max(1.0e-9) * 0.5
    }

    pub fn corner_radius(&self) -> f64 {
        self.radius.clamp(0.0, self.half_y().min(self.half_z()))
    }

    pub fn zone_for_point(&self, point: [f64; 3]) -> Option<TubeZone> {
        self.boundary()
            .nearest(point[1], point[2])
            .map(|(_, _, zone)| zone)
    }

    fn boundary(&self) -> TubeBoundary {
        TubeBoundary::new(self)
    }
}

/// One point on the tube perimeter, already shifted to section-local YZ.
#[derive(Clone, Copy, Debug)]
struct BoundarySample {
    y: f64,
    z: f64,
    perimeter: f64,
    zone: TubeZone,
}

#[derive(Clone, Debug)]
struct TubeBoundary {
    samples: Vec<BoundarySample>,
    perimeter: f64,
}

impl TubeBoundary {
    fn new(section: &TubeSection) -> Self {
        let half_y = section.half_y();
        let half_z = section.half_z();
        let radius = section.corner_radius();
        let mut samples = Vec::new();
        let mut perimeter = 0.0;
        let face_steps = 24usize;
        let corner_steps = 20usize;
        macro_rules! push {
            ($y:expr, $z:expr, $zone:expr $(,)?) => {
                samples.push(BoundarySample {
                    y: $y,
                    z: $z,
                    perimeter,
                    zone: $zone,
                })
            };
        }

        // Right face, bottom to top.
        for index in 0..=face_steps {
            let t = index as f64 / face_steps as f64;
            let z = -half_z + radius + (2.0 * (half_z - radius)) * t;
            push!(half_y, z, TubeZone::RightFace);
            if index < face_steps {
                perimeter += 2.0 * (half_z - radius) / face_steps as f64;
            }
        }
        push!(half_y, half_z - radius, TubeZone::TopRightToRightBoundary);
        perimeter += std::f64::consts::FRAC_PI_2 * radius / corner_steps as f64;
        // Top-right corner.
        let corner_center_y = half_y - radius;
        let corner_center_z = half_z - radius;
        for index in 1..=corner_steps {
            let angle = std::f64::consts::FRAC_PI_2 * index as f64 / corner_steps as f64;
            let (sin, cos) = angle.sin_cos();
            push!(
                corner_center_y + radius * cos,
                corner_center_z + radius * sin,
                TubeZone::TopRightCorner,
            );
            if index < corner_steps {
                perimeter += std::f64::consts::FRAC_PI_2 * radius / corner_steps as f64;
            }
        }
        push!(half_y - radius, half_z, TubeZone::TopToTopRightBoundary);
        perimeter += 2.0 * (half_y - radius) / face_steps as f64;
        // Top face, right to left.
        for index in 1..=face_steps {
            let t = index as f64 / face_steps as f64;
            let y = half_y - radius - 2.0 * (half_y - radius) * t;
            push!(y, half_z, TubeZone::TopFace);
            if index < face_steps {
                perimeter += 2.0 * (half_y - radius) / face_steps as f64;
            }
        }
        push!(-half_y + radius, half_z, TubeZone::TopLeftToTopBoundary);
        perimeter += std::f64::consts::FRAC_PI_2 * radius / corner_steps as f64;
        // Top-left corner.
        let corner_center_y = -half_y + radius;
        for index in 1..=corner_steps {
            let angle = std::f64::consts::FRAC_PI_2
                + std::f64::consts::FRAC_PI_2 * index as f64 / corner_steps as f64;
            let (sin, cos) = angle.sin_cos();
            push!(
                corner_center_y + radius * cos,
                corner_center_z + radius * sin,
                TubeZone::TopLeftCorner,
            );
            if index < corner_steps {
                perimeter += std::f64::consts::FRAC_PI_2 * radius / corner_steps as f64;
            }
        }
        push!(-half_y, half_z - radius, TubeZone::LeftToTopLeftBoundary);
        perimeter += 2.0 * (half_z - radius) / face_steps as f64;
        // Left face, top to bottom.
        for index in 1..=face_steps {
            let t = index as f64 / face_steps as f64;
            let z = half_z - radius - 2.0 * (half_z - radius) * t;
            push!(-half_y, z, TubeZone::LeftFace);
            if index < face_steps {
                perimeter += 2.0 * (half_z - radius) / face_steps as f64;
            }
        }
        push!(
            -half_y,
            -half_z + radius,
            TubeZone::BottomLeftToLeftBoundary,
        );
        perimeter += std::f64::consts::FRAC_PI_2 * radius / corner_steps as f64;
        // Bottom-left corner.
        let corner_center_z = -half_z + radius;
        for index in 1..=corner_steps {
            let angle = std::f64::consts::PI
                + std::f64::consts::FRAC_PI_2 * index as f64 / corner_steps as f64;
            let (sin, cos) = angle.sin_cos();
            push!(
                corner_center_y + radius * cos,
                corner_center_z + radius * sin,
                TubeZone::BottomLeftCorner,
            );
            if index < corner_steps {
                perimeter += std::f64::consts::FRAC_PI_2 * radius / corner_steps as f64;
            }
        }
        push!(
            -half_y + radius,
            -half_z,
            TubeZone::BottomToBottomLeftBoundary,
        );
        perimeter += 2.0 * (half_y - radius) / face_steps as f64;
        // Bottom face, left to right.
        for index in 1..=face_steps {
            let t = index as f64 / face_steps as f64;
            let y = -half_y + radius + 2.0 * (half_y - radius) * t;
            push!(y, -half_z, TubeZone::BottomFace);
            if index < face_steps {
                perimeter += 2.0 * (half_y - radius) / face_steps as f64;
            }
        }
        push!(
            half_y - radius,
            -half_z,
            TubeZone::BottomRightToBottomBoundary,
        );
        perimeter += std::f64::consts::FRAC_PI_2 * radius / corner_steps as f64;
        let corner_center_y = half_y - radius;
        for index in 1..=corner_steps {
            let angle = 3.0 * std::f64::consts::FRAC_PI_2
                + std::f64::consts::FRAC_PI_2 * index as f64 / corner_steps as f64;
            let (sin, cos) = angle.sin_cos();
            push!(
                corner_center_y + radius * cos,
                corner_center_z + radius * sin,
                TubeZone::BottomRightCorner,
            );
            if index < corner_steps {
                perimeter += std::f64::consts::FRAC_PI_2 * radius / corner_steps as f64;
            }
        }
        push!(
            half_y,
            -half_z + radius,
            TubeZone::RightToBottomRightBoundary,
        );
        perimeter += 0.0;

        // Add a final closing position at the same point as the first sample.
        if let Some(first) = samples.first().copied() {
            samples.push(BoundarySample {
                y: first.y,
                z: first.z,
                perimeter,
                zone: TubeZone::RightFace,
            });
        }

        Self { samples, perimeter }
    }

    fn nearest(&self, y: f64, z: f64) -> Option<(f64, f64, TubeZone)> {
        let mut best: Option<(f64, f64, TubeZone)> = None;
        for index in 0..self.samples.len().saturating_sub(1) {
            let start = self.samples[index];
            let end = self.samples[index + 1];
            let dy = end.y - start.y;
            let dz = end.z - start.z;
            let length_squared = dy * dy + dz * dz;
            if length_squared <= 1.0e-18 {
                continue;
            }
            let t = (((y - start.y) * dy + (z - start.z) * dz) / length_squared).clamp(0.0, 1.0);
            let py = start.y + dy * t;
            let pz = start.z + dz * t;
            let distance = (y - py).hypot(z - pz);
            if best
                .map(|(_, best_distance, _)| distance < best_distance)
                .unwrap_or(true)
            {
                let perimeter = start.perimeter + (end.perimeter - start.perimeter) * t;
                best = Some((perimeter, distance, start.zone));
            }
        }
        best
    }
}

/// Result of comparing a candidate loop with the tube perimeter.
#[derive(Clone, Debug)]
pub struct MachiningSectionCandidate {
    pub unit_id: UnitId,
    pub x_min: f64,
    pub x_max: f64,
    pub winding: i32,
    pub maximum_deviation: f64,
    pub coverage_gap_bins: usize,
    pub zone_mask: [bool; 16],
}

#[derive(Clone, Debug)]
pub struct MachiningSection {
    pub unit_id: UnitId,
    pub boundary_units: Vec<UnitId>,
    pub reference_plane: Option<crate::cam_end::Plane>,
    pub x_min: f64,
    pub x_max: f64,
    pub winding: i32,
    pub zone_mask: [bool; 16],
}

#[derive(Clone, Debug, Default)]
pub struct MachiningInterval {
    pub id: u32,
    pub x_start: f64,
    pub x_end: f64,
    pub units: Vec<UnitId>,
}

/// One 16-zone bucket inside a section-delimited machining group.
#[derive(Clone, Debug)]
pub struct ZoneUnitGroup {
    pub zone: TubeZone,
    pub units: Vec<UnitId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EndCutSide {
    #[default]
    Section,
    Left,
    Right,
}

impl EndCutSide {
    pub fn label(self) -> &'static str {
        match self {
            Self::Section => "未配对/修边断面",
            Self::Left => "左端面（+X 修正）",
            Self::Right => "右端面（−X 修正）",
        }
    }
}

/// A finished part has two boundaries. Units outside paired parts stay visible
/// in a separate group rather than being silently attached to a cut.
#[derive(Clone, Debug)]
pub struct MachiningGroup {
    pub id: u32,
    pub x_start: f64,
    pub x_end: f64,
    pub left_section: Option<UnitId>,
    pub right_section: Option<UnitId>,
    pub units: Vec<UnitId>,
    pub zone_groups: Vec<ZoneUnitGroup>,
}

/// One unit in the deterministic machining order preview.
#[derive(Clone, Debug)]
pub struct PlanUnit {
    pub unit_id: UnitId,
    pub zone: TubeZone,
    pub order: u32,
    pub machining_cut: bool,
    pub direction: UnitDirection,
    pub start_point: [f64; 3],
    pub end_point: [f64; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UnitDirection {
    #[default]
    Forward,
    Reverse,
}

/// Consecutive operations from one source group in the execution plan.
#[derive(Clone, Debug)]
pub struct PlanGroup {
    pub group_id: u32,
    pub x_start: f64,
    pub x_end: f64,
    pub units: Vec<PlanUnit>,
}

/// Deterministic machining order with derived directions and entry points.
#[derive(Clone, Debug, Default)]
pub struct CamPlan {
    pub groups: Vec<PlanGroup>,
}

impl CamPlan {
    pub fn units(&self) -> impl Iterator<Item = &PlanUnit> {
        self.groups.iter().flat_map(|group| &group.units)
    }
}

pub enum OrderEdit {
    Move {
        units: BTreeSet<UnitId>,
        target: UnitId,
        after: bool,
    },
    Prioritize {
        units: BTreeSet<UnitId>,
        clicked: Vec<UnitId>,
    },
}

#[derive(Clone, Debug)]
pub struct UnitZoneProfile {
    pub zone_lengths: [f64; 16],
    pub touched_zones: [bool; 16],
    pub owner_zone: Option<TubeZone>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RotationDirection {
    #[default]
    CounterClockwise,
    Clockwise,
}

#[derive(Clone, Debug)]
pub struct CamAnalysis {
    pub tube_candidates: Vec<TubeCandidate>,
    pub tube_section: Option<TubeSection>,
    tube_cleared: bool,
    pub machining_candidates: Vec<MachiningSectionCandidate>,
    pub machining_sections: Vec<MachiningSection>,
    pub intervals: Vec<MachiningInterval>,
    pub groups: Vec<MachiningGroup>,
    pub plan: CamPlan,
    pub zone_profiles: BTreeMap<UnitId, UnitZoneProfile>,
    pub lazy_rotation: bool,
    pub rotation_direction: RotationDirection,
    pub machine_start: [f64; 3],
    pub section_pairs: Vec<(UnitId, UnitId)>,
    pub trim_sections: BTreeSet<UnitId>,
    pub grouping_errors: Vec<String>,
    /// Explicit choices, separate from automatically detected sections/entries.
    pub section_overrides: BTreeMap<UnitId, bool>,
    pub manual_orders: BTreeMap<(Option<UnitId>, Option<UnitId>), Vec<UnitId>>,
    pub execution_order: Vec<UnitId>,
    pub pending_arrangements: Vec<String>,
    pub z_overrides: BTreeMap<UnitId, f64>,
    pub logical_faces: BTreeMap<UnitId, crate::cam_end::LogicalFace>,
    pub path_overrides: BTreeMap<UnitId, crate::cam_manual::Choice>,
    pub recognition_close_tolerance: f64,
}

/// Formal machining choices only; paths, fitted candidates and trajectories are rebuilt.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MachiningSetup {
    pub tube: Option<TubeSection>,
    pub tube_cleared: bool,
    pub lazy_rotation: bool,
    pub rotation_direction: RotationDirection,
    pub sections: BTreeMap<UnitId, bool>,
    pub pairs: Vec<(UnitId, UnitId)>,
    pub trims: BTreeSet<UnitId>,
    pub orders: Vec<ManualOrder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub execution_order: Vec<UnitId>,
    pub pending: Vec<String>,
    #[serde(default)]
    pub z_overrides: BTreeMap<UnitId, f64>,
    #[serde(default)]
    pub logical_faces: BTreeMap<UnitId, crate::cam_end::LogicalFace>,
    #[serde(default)]
    pub path_overrides: BTreeMap<UnitId, crate::cam_manual::Choice>,
    #[serde(default = "default_recognition_close_tolerance")]
    pub recognition_close_tolerance: f64,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ManualOrder {
    pub left: Option<UnitId>,
    pub right: Option<UnitId>,
    pub units: Vec<UnitId>,
}

impl Default for CamAnalysis {
    fn default() -> Self {
        Self {
            tube_candidates: Vec::new(),
            tube_section: None,
            tube_cleared: false,
            machining_candidates: Vec::new(),
            machining_sections: Vec::new(),
            intervals: Vec::new(),
            groups: Vec::new(),
            plan: CamPlan::default(),
            zone_profiles: BTreeMap::new(),
            lazy_rotation: true,
            rotation_direction: RotationDirection::CounterClockwise,
            machine_start: [0.0; 3],
            section_pairs: Vec::new(),
            trim_sections: BTreeSet::new(),
            grouping_errors: Vec::new(),
            section_overrides: BTreeMap::new(),
            manual_orders: BTreeMap::new(),
            execution_order: Vec::new(),
            pending_arrangements: Vec::new(),
            z_overrides: BTreeMap::new(),
            logical_faces: BTreeMap::new(),
            path_overrides: BTreeMap::new(),
            recognition_close_tolerance: default_recognition_close_tolerance(),
        }
    }
}

impl CamAnalysis {
    pub fn recognition_closed(&self, display: &DisplayData, cam: &CamModel, id: UnitId) -> bool {
        cam.unit(id).is_some_and(|unit| {
            unit.closed
                || ordered_unit_points(display, cam, id).is_some_and(|points| {
                    recognition_closed_path(unit, &points, self.recognition_close_tolerance)
                })
        })
    }

    pub fn set_recognition_close_tolerance(
        &mut self,
        value: f64,
        display: &DisplayData,
        cam: &CamModel,
    ) -> bool {
        if !value.is_finite() || value < 0.0 || self.recognition_close_tolerance == value {
            return false;
        }
        self.recognition_close_tolerance = value;
        *self = self.reconcile(cam, cam, display);
        true
    }

    pub fn z_offset(&self, unit: UnitId, default: f64) -> f64 {
        self.z_overrides.get(&unit).copied().unwrap_or(default)
    }

    pub fn max_z_offset(&self, default: f64) -> f64 {
        self.plan
            .groups
            .iter()
            .flat_map(|g| &g.units)
            .map(|u| self.z_offset(u.unit_id, default))
            .fold(0.0, f64::max)
    }

    pub fn setup(&self) -> MachiningSetup {
        MachiningSetup {
            tube: self.tube_section.clone(),
            tube_cleared: self.tube_cleared,
            lazy_rotation: self.lazy_rotation,
            rotation_direction: self.rotation_direction,
            sections: self.section_overrides.clone(),
            pairs: self.section_pairs.clone(),
            trims: self.trim_sections.clone(),
            pending: self.pending_arrangements.clone(),
            z_overrides: self.z_overrides.clone(),
            logical_faces: self.logical_faces.clone(),
            path_overrides: self.path_overrides.clone(),
            recognition_close_tolerance: self.recognition_close_tolerance,
            execution_order: self.execution_order.clone(),
            orders: self
                .manual_orders
                .iter()
                .map(|((left, right), units)| ManualOrder {
                    left: *left,
                    right: *right,
                    units: units.clone(),
                })
                .collect(),
        }
    }

    pub fn restore_setup(
        setup: MachiningSetup,
        display: &DisplayData,
        cam: &CamModel,
    ) -> Result<Self, String> {
        Self::restore_choices(setup, display, cam, true)
    }

    pub fn restore_history(
        setup: MachiningSetup,
        display: &DisplayData,
        cam: &CamModel,
    ) -> Result<Self, String> {
        Self::restore_choices(setup, display, cam, false)
    }

    fn restore_choices(
        setup: MachiningSetup,
        display: &DisplayData,
        cam: &CamModel,
        reconcile: bool,
    ) -> Result<Self, String> {
        if !setup.recognition_close_tolerance.is_finite() || setup.recognition_close_tolerance < 0.0 {
            return Err("项目识别闭合容差必须为有限非负值".into());
        }
        if setup.z_overrides.values().any(|h| !h.is_finite() || *h < 0.0)
        {
            return Err("项目单元 Z 修正必须为有限非负值".into());
        }
        if let Some(tube) = &setup.tube {
            if ![
                tube.center_y,
                tube.center_z,
                tube.size_y,
                tube.size_z,
                tube.radius,
            ]
            .iter()
            .all(|v| v.is_finite())
                || tube.size_y <= 0.0
                || tube.size_z <= 0.0
                || tube.radius < 0.0
            {
                return Err("项目方管截面参数无效".into());
            }
        }
        if setup.path_overrides.values().any(|c| c.start.is_some_and(|p|!p.iter().all(|v|v.is_finite()))) {
            return Err("项目人工起点包含无效坐标".into());
        }
        let mut face_members = BTreeSet::new();
        for (anchor, face) in &setup.logical_faces {
            if face.members.first() != Some(anchor) || !face.plane.valid() || face.members.iter().any(|id| !face_members.insert(*id)) {
                return Err("项目逻辑端面的成员或参考面无效".into());
            }
        }
        let units: BTreeSet<_> = cam.units.iter().map(|u| u.id).collect();
        let refs: Vec<_> = setup
            .sections
            .keys()
            .copied()
            .chain(setup.pairs.iter().flat_map(|(l, r)| [*l, *r]))
            .chain(setup.trims.iter().copied())
            .chain(setup.path_overrides.keys().copied())
            .chain(setup.execution_order.iter().copied())
            .chain(setup.logical_faces.values().flat_map(|f| f.members.iter().copied()))
            .chain(
                setup
                    .orders
                    .iter()
                    .flat_map(|o| o.units.iter().copied().chain(o.left).chain(o.right)),
            )
            .collect();
        if refs.iter().any(|id| !units.contains(id)) {
            return Err("项目加工安排引用了不存在或已排除的单元，已停止打开".into());
        }
        let mut analysis = Self {
            tube_section: setup.tube,
            tube_cleared: setup.tube_cleared,
            lazy_rotation: setup.lazy_rotation,
            rotation_direction: setup.rotation_direction,
            section_overrides: setup.sections,
            section_pairs: setup.pairs,
            trim_sections: setup.trims,
            manual_orders: setup
                .orders
                .into_iter()
                .map(|o| ((o.left, o.right), o.units))
                .collect(),
            execution_order: setup.execution_order,
            pending_arrangements: setup.pending,
            z_overrides: setup.z_overrides,
            logical_faces: setup.logical_faces,
            path_overrides: setup.path_overrides,
            recognition_close_tolerance: setup.recognition_close_tolerance,
            ..Default::default()
        };
        if reconcile {
            // Project loading reconciles identities; same-geometry undo restores exact formal choices.
            Ok(analysis.reconcile(cam, cam, display))
        } else {
            analysis.tube_candidates = detect_tube_candidates(display, cam, analysis.recognition_close_tolerance);
            if analysis.tube_section.is_some() {
                analysis.rebuild_after_tube(display, cam);
            } else {
                analysis.rebuild_without_tube_section(display, cam);
            }
            Ok(analysis)
        }
    }

    /// Rebuild derived geometry while retaining only exact source-member identities.
    pub fn reconcile(&self, old: &CamModel, cam: &CamModel, display: &DisplayData) -> Self {
        let old_units: BTreeMap<_, _> = old.units.iter().map(|u| (u.id, u)).collect();
        let new_units: BTreeMap<_, _> = cam.units.iter().map(|u| (u.id, u)).collect();
        let valid = |id| match (old_units.get(&id), new_units.get(&id)) {
            (Some(a), Some(b)) => a.members == b.members && a.closed == b.closed,
            _ => false,
        };
        let mut next = Self {
            tube_candidates: detect_tube_candidates(display, cam, self.recognition_close_tolerance),
            recognition_close_tolerance: self.recognition_close_tolerance,
            tube_section: self.tube_section.clone(),
            tube_cleared: self.tube_cleared,
            lazy_rotation: self.lazy_rotation,
            rotation_direction: self.rotation_direction,
            machine_start: self.machine_start,
            pending_arrangements: self.pending_arrangements.clone(),
            ..Default::default()
        };
        let mut invalid_faces = BTreeSet::new();
        for (anchor, face) in &self.logical_faces {
            if face.members.iter().all(|id| valid(*id)) {
                next.logical_faces.insert(*anchor, face.clone());
            } else {
                invalid_faces.insert(*anchor);
                next.pending_arrangements.push(format!("逻辑端面 #{:08X} 有成员被拆分、删除或排除，已取消该端面，请重新指定",anchor.0));
            }
        }
        for section in &self.machining_sections {
            if !valid(section.unit_id) {
                next.pending_arrangements.push(format!(
                    "断面 #{:08X} 的成员或闭合状态已改变，请重新指定断面及配对",
                    section.unit_id.0
                ));
            }
        }
        for (id, choice) in &self.path_overrides {
            if valid(*id) {
                let mut choice = choice.clone();
                if let Some(point) = choice.start {
                    let nearest = ordered_unit_points(display,cam,*id).and_then(|path|crate::cam_manual::nearest(&path,point,cam.unit(*id)?.closed));
                    if nearest.is_none_or(|p|distance3(p,point)>JOIN_TOLERANCE) {
                        choice.start = None;
                        next.pending_arrangements.push(format!("单元 #{:08X} 的人工起点已离开原路径，已恢复自动起点",id.0));
                    }
                }
                if choice.direction.is_some() || choice.start.is_some() { next.path_overrides.insert(*id,choice); }
            } else {
                next.pending_arrangements.push(format!("单元 #{:08X} 的人工方向/起点已失效，请重新指定",id.0));
            }
        }
        for (id, height) in &self.z_overrides {
            if valid(*id) {
                next.z_overrides.insert(*id, *height);
            } else {
                next.pending_arrangements.push(format!(
                    "单元 #{:08X} 的 Z 修正覆盖已失效（原值 {:.3} mm），请核对新单元", id.0, height
                ));
            }
        }
        for (id, enabled) in &self.section_overrides {
            if valid(*id) && !invalid_faces.contains(id) {
                next.section_overrides.insert(*id, *enabled);
            } else {
                next.pending_arrangements
                    .push(format!("单元 #{:08X} 的断面指定已失效", id.0));
            }
        }
        for (l, r) in &self.section_pairs {
            if valid(*l) && valid(*r) && !invalid_faces.contains(l) && !invalid_faces.contains(r) {
                next.section_pairs.push((*l, *r));
            } else {
                next.pending_arrangements
                    .push(format!("端面配对 #{:08X} / #{:08X} 已失效", l.0, r.0));
            }
        }
        for id in &self.trim_sections {
            if valid(*id) && !invalid_faces.contains(id) {
                next.trim_sections.insert(*id);
            } else {
                next.pending_arrangements
                    .push(format!("修边断面 #{:08X} 已失效", id.0));
            }
        }
        // Numeric group IDs change after edits; boundaries are the stable group key.
        for (key, order) in &self.manual_orders {
            if key.0.is_some_and(|id| !valid(id) || invalid_faces.contains(&id)) || key.1.is_some_and(|id| !valid(id) || invalid_faces.contains(&id)) {
                next.pending_arrangements
                    .push("手动排序所属的端面组已失效，请重新安排".into());
                continue;
            }
            let retained: Vec<_> = order.iter().copied().filter(|id| valid(*id)).collect();
            for id in order.iter().filter(|id| !valid(**id)) {
                next.pending_arrangements.push(format!(
                    "手动排序单元 #{:08X} 已拆分、连接或删除，保留其他有效单元的相对顺序",
                    id.0
                ));
            }
            next.manual_orders.insert(*key, retained);
        }
        for id in &self.execution_order {
            if valid(*id) {
                next.execution_order.push(*id);
            } else {
                next.pending_arrangements.push(format!(
                    "人工执行顺序中的单元 #{:08X} 已拆分、连接或删除，保留其他有效单元的相对顺序",
                    id.0
                ));
            }
        }
        if next.execution_order.len() < 2 {
            next.execution_order.clear();
        }
        match self.tube_section.as_ref().map(|s| s.source) {
            Some(SectionSource::Manual) => next.rebuild_after_tube(display, cam),
            None if self.tube_cleared => next.rebuild_without_tube_section(display, cam),
            _ => {
                next.tube_section = None;
                next.try_auto_tube_section(display, cam);
                if next.tube_section.is_none() {
                    next.rebuild_without_tube_section(display, cam);
                }
            }
        }
        for (id, enabled) in &next.section_overrides {
            if *enabled && !next.machining_sections.iter().any(|s| s.boundary_units.contains(id)) {
                next.pending_arrangements.push(format!(
                    "单元 #{:08X} 的人工断面指定不再满足当前截面/路径条件",
                    id.0
                ));
            }
        }
        for (l, r) in &self.section_pairs {
            if valid(*l) && valid(*r) && !next.section_pairs.contains(&(*l, *r)) {
                next.pending_arrangements.push(format!(
                    "端面配对 #{:08X} / #{:08X} 不再满足断面条件",
                    l.0, r.0
                ));
            }
        }
        for (key, order) in &mut next.manual_orders {
            let groups:Vec<_>=next.groups.iter().filter(|g|(g.left_section,g.right_section)==*key).collect();
            let before = order.len();
            order.retain(|id| {
                groups.iter().any(|g| g.units.contains(id))
                    && !next.machining_sections.iter().any(|s| s.boundary_units.contains(id))
            });
            if order.len() != before {
                next.pending_arrangements
                    .push("部分手动顺序的单元已离开原端面组，需重新确认安排".into());
            }
        }
        next.pending_arrangements.sort();
        next.pending_arrangements.dedup();
        next
    }

    fn apply_manual_orders(&mut self) {
        if self.execution_order.len() >= 2 {
            self.apply_execution_order();
            return;
        }
        for plan in &mut self.plan.groups {
            let Some(group) = self.groups.iter().find(|g| g.id == plan.group_id) else {
                continue;
            };
            let Some(order) = self
                .manual_orders
                .get(&(group.left_section, group.right_section))
            else {
                continue;
            };
            // New units retain their generated slots; old units retain relative order.
            let ranks: BTreeMap<_, _> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
            let slots: Vec<_> = plan
                .units
                .iter()
                .enumerate()
                .filter(|(_, u)| !u.machining_cut && ranks.contains_key(&u.unit_id))
                .map(|(i, _)| i)
                .collect();
            let mut units: Vec<_> = slots.iter().map(|i| plan.units[*i].clone()).collect();
            units.sort_by_key(|u| ranks[&u.unit_id]);
            for (slot, unit) in slots.into_iter().zip(units) {
                plan.units[slot] = unit;
            }
        }
    }

    fn apply_execution_order(&mut self) {
        let ranks: BTreeMap<_, _> = self
            .execution_order
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, index))
            .collect();
        let mut plan: Vec<_> = std::mem::take(&mut self.plan.groups)
            .into_iter()
            .flat_map(|group| {
                let origin = (group.group_id, group.x_start, group.x_end);
                group.units.into_iter().map(move |unit| (origin, unit))
            })
            .collect();
        // Units without a saved rank keep the slot assigned by the automatic plan.
        let slots: Vec<_> = plan
            .iter()
            .enumerate()
            .filter_map(|(index, (_, unit))| ranks.contains_key(&unit.unit_id).then_some(index))
            .collect();
        let mut ranked: Vec<_> = slots.iter().map(|&index| plan[index].clone()).collect();
        ranked.sort_by_key(|(_, unit)| ranks[&unit.unit_id]);
        for (slot, item) in slots.into_iter().zip(ranked) {
            plan[slot] = item;
        }
        // A source group can appear in multiple runs after interleaving.
        for ((group_id, x_start, x_end), unit) in plan {
            if let Some(last) = self
                .plan
                .groups
                .last_mut()
                .filter(|last| last.group_id == group_id)
            {
                last.units.push(unit);
            } else {
                self.plan.groups.push(PlanGroup {
                    group_id,
                    x_start,
                    x_end,
                    units: vec![unit],
                });
            }
        }
    }

    pub fn section_for_unit(&self, unit: UnitId) -> Option<&MachiningSection> {
        self.machining_sections.iter().find(|s| s.boundary_units.contains(&unit))
    }
    pub fn section_path(&self, unit: UnitId, display: &DisplayData, cam: &CamModel) -> Option<Vec<[f64;3]>> {
        let face = self.section_for_unit(unit)?;
        if let (Some(plane), Some(tube)) = (face.reference_plane, self.tube_section.as_ref()) {
            let boundary = TubeBoundary::new(tube);
            let mut points:Vec<_> = boundary.samples.iter().map(|s| {
                let (y,z)=(s.y+tube.center_y,s.z+tube.center_z); [plane.x(y,z),y,z]
            }).collect();
            if let Some(first)=points.first().copied() {points.push(first);}
            Some(points)
        } else { ordered_unit_points(display,cam,face.unit_id) }
    }
    pub fn apply_logical_face(&mut self, members:BTreeSet<UnitId>, plane:crate::cam_end::Plane, display:&DisplayData, cam:&CamModel) -> Result<(),String> {
        if self.tube_section.is_none() || members.is_empty() || !plane.valid() {return Err("请指定方管截面、成员及有效参考面".into());}
        crate::cam_end::points(display,cam,&members)?;
        if self.logical_faces.values().any(|face| !face.members.is_disjoint(&members)) {
            return Err("所选成员已属于逻辑端面，请先取消原端面再重新组合".into());
        }
        let affected:BTreeSet<_>=self.machining_sections.iter().filter(|s|s.boundary_units.iter().any(|id|members.contains(id))).map(|s|s.unit_id).collect();
        self.section_pairs.retain(|(l,r)|!affected.contains(l)&&!affected.contains(r));
        self.trim_sections.retain(|id|!affected.contains(id));
        for id in &members {self.section_overrides.remove(id);}
        self.logical_faces.insert(*members.first().unwrap(),crate::cam_end::LogicalFace{members,plane});
        self.rebuild_after_tube(display,cam);
        Ok(())
    }

    pub fn end_cut_side(&self, unit: UnitId) -> EndCutSide {
        let unit=self.section_for_unit(unit).map(|s|s.unit_id).unwrap_or(unit);
        for group in &self.groups {
            if group.left_section.is_some() && group.right_section.is_some() {
                if group.left_section == Some(unit) {
                    return EndCutSide::Left;
                }
                if group.right_section == Some(unit) {
                    return EndCutSide::Right;
                }
            }
        }
        EndCutSide::Section
    }

    pub fn pair_sections(
        &mut self,
        left: UnitId,
        right: UnitId,
        display: &DisplayData,
        cam: &CamModel,
    ) -> Result<(), String> {
        if left == right
            || ![left, right]
                .iter()
                .all(|id| self.machining_sections.iter().any(|s| s.boundary_units.contains(id)))
        {
            return Err("请选择两个不同的加工断面".to_string());
        }
        let left=self.section_for_unit(left).map(|s|s.unit_id).unwrap_or(left);
        let right=self.section_for_unit(right).map(|s|s.unit_id).unwrap_or(right);
        if left == right { return Err("请选择两个不同的逻辑端面".into()); }
        let l = self.section_path(left,display,cam).ok_or("左断面路径不完整")?;
        let r = self.section_path(right,display,cam).ok_or("右断面路径不完整")?;
        check_boundary_pair(&l, &r)?;
        self.section_overrides.insert(left, true);
        self.section_overrides.insert(right, true);
        self.section_pairs
            .retain(|(a, b)| ![left, right].contains(a) && ![left, right].contains(b));
        self.section_pairs.push((left, right));
        self.trim_sections.remove(&left);
        self.trim_sections.remove(&right);
        self.rebuild_groups(display, cam);
        self.rebuild_intervals();
        self.rebuild_plan(display, cam);
        Ok(())
    }

    pub fn reset_section_pairs(&mut self, display: &DisplayData, cam: &CamModel) {
        self.section_pairs.clear();
        self.rebuild_groups(display, cam);
        self.rebuild_intervals();
        self.rebuild_plan(display, cam);
    }

    pub fn set_trim_section(
        &mut self,
        unit: UnitId,
        trim: bool,
        display: &DisplayData,
        cam: &CamModel,
    ) {
        let unit=self.section_for_unit(unit).map(|s|s.unit_id).unwrap_or(unit);
        if trim {
            self.section_overrides.insert(unit, true);
            self.trim_sections.insert(unit);
        } else {
            self.trim_sections.remove(&unit);
        }
        self.section_pairs.retain(|(l, r)| *l != unit && *r != unit);
        self.rebuild_groups(display, cam);
        self.rebuild_intervals();
        self.rebuild_plan(display, cam);
    }

    pub fn set_machine_start(&mut self, display: &DisplayData, cam: &CamModel, start: [f64; 3]) {
        if self.machine_start != start {
            self.machine_start = start;
            self.rebuild_plan(display, cam);
        }
    }
    pub fn build(display: &DisplayData, cam: &CamModel) -> Self {
        let mut analysis = Self::default();
        analysis.tube_candidates = detect_tube_candidates(display, cam, analysis.recognition_close_tolerance);
        analysis.try_auto_tube_section(display, cam);
        if analysis.tube_section.is_none() {
            analysis.rebuild_without_tube_section(display, cam);
        }
        analysis
    }

    pub fn apply_tube_candidate(&mut self, index: usize, display: &DisplayData, cam: &CamModel) {
        let Some(candidate) = self.tube_candidates.get(index).cloned() else {
            return;
        };
        self.tube_section = Some(candidate.to_section(SectionSource::Auto));
        self.tube_cleared = false;
        self.rebuild_after_tube(display, cam);
    }

    pub fn apply_manual_tube(
        &mut self,
        mut section: TubeSection,
        display: &DisplayData,
        cam: &CamModel,
    ) {
        section.source = SectionSource::Manual;
        self.tube_section = Some(section);
        self.tube_cleared = false;
        self.rebuild_after_tube(display, cam);
    }

    pub fn apply_machining_candidate(
        &mut self,
        index: usize,
        display: &DisplayData,
        cam: &CamModel,
    ) {
        let Some(candidate) = self.machining_candidates.get(index).cloned() else {
            return;
        };
        self.section_overrides.insert(candidate.unit_id, true);
        if self
            .machining_sections
            .iter()
            .any(|section| section.boundary_units.contains(&candidate.unit_id))
        {
            return;
        }
        self.machining_sections.push(MachiningSection {
            unit_id: candidate.unit_id,
            boundary_units: vec![candidate.unit_id],
            reference_plane: None,
            x_min: candidate.x_min,
            x_max: candidate.x_max,
            winding: candidate.winding,
            zone_mask: candidate.zone_mask,
        });
        self.machining_sections.sort_by(|left, right| {
            left.x_min
                .partial_cmp(&right.x_min)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        self.rebuild_groups(display, cam);
        self.rebuild_intervals();
        self.rebuild_plan(display, cam);
    }

    /// Mark a closed or recognition-closed unit as a machining cut; keep its real cutting topology.
    pub fn apply_manual_machining_section(
        &mut self,
        unit_id: UnitId,
        display: &DisplayData,
        cam: &CamModel,
    ) -> bool {
        if self.tube_section.is_none()
            || self
                .machining_sections
                .iter()
                .any(|section| section.boundary_units.contains(&unit_id))
        {
            return false;
        }
        if !self.recognition_closed(display,cam,unit_id) {return false;}
        let Some((x_min, x_max)) = unit_x_bounds(display, cam, unit_id) else {
            return false;
        };
        let zone_mask = self
            .zone_profiles
            .get(&unit_id)
            .map(|profile| profile.touched_zones)
            .unwrap_or([false; 16]);
        self.section_overrides.insert(unit_id, true);
        self.machining_sections.push(MachiningSection {
            unit_id,
            boundary_units: vec![unit_id],
            reference_plane: None,
            x_min,
            x_max,
            winding: 1,
            zone_mask,
        });
        self.machining_sections.sort_by(|left, right| {
            left.x_min
                .partial_cmp(&right.x_min)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        self.rebuild_groups(display, cam);
        self.rebuild_intervals();
        self.rebuild_plan(display, cam);
        true
    }

    /// Remove a machining section assignment.
    pub fn remove_machining_section(
        &mut self,
        unit_id: UnitId,
        display: &DisplayData,
        cam: &CamModel,
    ) -> bool {
        let unit_id=self.section_for_unit(unit_id).map(|s|s.unit_id).unwrap_or(unit_id);
        let before = self.machining_sections.len();
        if let Some(face)=self.logical_faces.remove(&unit_id) {
            for member in face.members {self.section_overrides.insert(member,false);}
        }
        self.section_overrides.insert(unit_id, false);
        self.machining_sections
            .retain(|section| section.unit_id != unit_id);
        if self.machining_sections.len() == before {
            return false;
        }
        self.rebuild_groups(display, cam);
        self.rebuild_intervals();
        self.rebuild_plan(display, cam);
        true
    }

    pub fn clear_tube_section(&mut self, display: &DisplayData, cam: &CamModel) {
        self.tube_section = None;
        self.tube_cleared = true;
        self.rebuild_without_tube_section(display, cam);
    }

    /// Fallback planning when no tube section can be determined: process the
    /// machining units directly in X order without section/zone analysis.
    fn rebuild_without_tube_section(&mut self, display: &DisplayData, cam: &CamModel) {
        self.machining_candidates.clear();
        self.machining_sections.clear();
        self.section_pairs.clear();
        self.trim_sections.clear();
        self.grouping_errors.clear();
        self.zone_profiles.clear();
        self.intervals.clear();
        self.groups.clear();
        self.plan.groups.clear();

        let mut unit_ids: Vec<UnitId> = cam.units.iter().map(|unit| unit.id).collect();
        if unit_ids.is_empty() {
            return;
        }
        unit_ids.sort_by(|left, right| {
            let left_x = unit_x_bounds(display, cam, *left)
                .map(|(minimum, _)| minimum)
                .unwrap_or(f64::INFINITY);
            let right_x = unit_x_bounds(display, cam, *right)
                .map(|(minimum, _)| minimum)
                .unwrap_or(f64::INFINITY);
            left_x
                .partial_cmp(&right_x)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.cmp(right))
        });

        let mut planned = Vec::new();
        for (index, unit_id) in unit_ids.iter().enumerate() {
            planned.push(PlanUnit {
                unit_id: *unit_id,
                zone: TubeZone::TopFace,
                order: index as u32 + 1,
                machining_cut: false,
                direction: UnitDirection::Forward,
                start_point: [0.0; 3],
                end_point: [0.0; 3],
            });
        }
        let x_start = unit_ids
            .iter()
            .filter_map(|unit_id| unit_x_bounds(display, cam, *unit_id))
            .map(|(minimum, _)| minimum)
            .fold(f64::INFINITY, f64::min);
        let x_end = unit_ids
            .iter()
            .filter_map(|unit_id| unit_x_bounds(display, cam, *unit_id))
            .map(|(_, maximum)| maximum)
            .fold(f64::NEG_INFINITY, f64::max);
        let x_start = if x_start.is_finite() { x_start } else { 0.0 };
        let x_end = if x_end.is_finite() { x_end } else { 0.0 };

        self.groups.push(MachiningGroup {
            id: 0,
            x_start,
            x_end,
            left_section: None,
            right_section: None,
            units: unit_ids.clone(),
            zone_groups: Vec::new(),
        });
        self.intervals.push(MachiningInterval {
            id: 0,
            x_start,
            x_end,
            units: unit_ids,
        });
        self.plan.groups.push(PlanGroup {
            group_id: 0,
            x_start,
            x_end,
            units: planned,
        });
        self.apply_manual_orders();
        self.refresh_plan_entries(display, cam);
    }

    fn try_auto_tube_section(&mut self, display: &DisplayData, cam: &CamModel) {
        let Some(best) = self.tube_candidates.first().cloned() else {
            return;
        };
        let equivalent = self.tube_candidates.iter().all(|candidate| {
            (candidate.center_y - best.center_y).abs() <= 0.1
                && (candidate.center_z - best.center_z).abs() <= 0.1
                && (candidate.size_y - best.size_y).abs() <= 0.1
                && (candidate.size_z - best.size_z).abs() <= 0.1
                && (candidate.radius - best.radius).abs() <= 0.1
        });
        if self.tube_candidates.len() == 1 || equivalent {
            self.tube_section = Some(best.to_section(SectionSource::Auto));
            self.rebuild_after_tube(display, cam);
        }
    }

    fn rebuild_after_tube(&mut self, display: &DisplayData, cam: &CamModel) {
        self.machining_candidates.clear();
        self.machining_sections.clear();
        self.intervals.clear();
        self.groups.clear();
        self.plan.groups.clear();
        self.zone_profiles.clear();
        let Some(section) = self.tube_section.clone() else {
            self.rebuild_without_tube_section(display, cam);
            return;
        };
        self.machining_candidates = detect_machining_candidates(display, cam, &section, self.recognition_close_tolerance);
        // High-confidence section candidates are applied automatically. The
        // candidate already passed winding/coverage checks; here we only require
        // a tight surface deviation and no meaningful uncovered gap.
        for candidate in &self.machining_candidates {
            if candidate.maximum_deviation <= 0.05 && candidate.coverage_gap_bins <= 1 {
                self.machining_sections.push(MachiningSection {
                    unit_id: candidate.unit_id,
                    boundary_units: vec![candidate.unit_id],
            reference_plane: None,
                    x_min: candidate.x_min,
                    x_max: candidate.x_max,
                    winding: candidate.winding,
                    zone_mask: candidate.zone_mask,
                });
            }
        }
        self.machining_sections.sort_by(|left, right| {
            left.x_min
                .partial_cmp(&right.x_min)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        self.zone_profiles = classify_units(display, cam, &section);
        self.machining_sections
            .retain(|s| self.section_overrides.get(&s.unit_id) != Some(&false));
        for (id, enabled) in &self.section_overrides {
            if !enabled || self.machining_sections.iter().any(|s| s.boundary_units.contains(id)) {
                continue;
            }
            if self.recognition_closed(display,cam,*id) {
                if let Some((x_min, x_max)) = unit_x_bounds(display, cam, *id) {
                    self.machining_sections.push(MachiningSection {
                        unit_id: *id,
                        boundary_units: vec![*id],
                        reference_plane: None,
                        x_min,
                        x_max,
                        winding: 1,
                        zone_mask: self
                            .zone_profiles
                            .get(id)
                            .map(|p| p.touched_zones)
                            .unwrap_or([false; 16]),
                    });
                }
            }
        }
        self.machining_sections
            .sort_by(|a, b| a.x_min.total_cmp(&b.x_min));
        let members:BTreeSet<_>=self.logical_faces.values().flat_map(|f|f.members.iter().copied()).collect();
        self.machining_sections.retain(|s|!members.contains(&s.unit_id));
        for (anchor,face) in &self.logical_faces {
            if face.members.iter().any(|id| cam.unit(*id).is_none()) {continue;}
            let reference:Vec<_>=TubeBoundary::new(&section).samples.iter().map(|s| {
                let (y,z)=(s.y+section.center_y,s.z+section.center_z); [face.plane.x(y,z),y,z]
            }).collect();
            let mut zone_mask=[false;16];
            for id in &face.members {if let Some(p)=self.zone_profiles.get(id) {for(i,touched)in p.touched_zones.iter().enumerate(){zone_mask[i]|=*touched;}}}
            self.machining_sections.push(MachiningSection {unit_id:*anchor,boundary_units:face.members.iter().copied().collect(),reference_plane:Some(face.plane),
                x_min:reference.iter().map(|p|p[0]).fold(f64::INFINITY,f64::min),x_max:reference.iter().map(|p|p[0]).fold(f64::NEG_INFINITY,f64::max),winding:0,zone_mask});
        }
        self.machining_sections.sort_by(|a,b|a.x_min.total_cmp(&b.x_min));
        self.rebuild_groups(display, cam);
        self.rebuild_intervals();
        self.rebuild_plan(display, cam);
    }

    fn rebuild_intervals(&mut self) {
        self.intervals = self
            .groups
            .iter()
            .map(|group| MachiningInterval {
                id: group.id,
                x_start: group.x_start,
                x_end: group.x_end,
                units: group
                    .units
                    .iter()
                    .copied()
                    .filter(|id| !self.machining_sections.iter().any(|s| s.boundary_units.contains(id)))
                    .collect(),
            })
            .collect();
    }

    fn rebuild_groups(&mut self, display: &DisplayData, cam: &CamModel) {
        self.groups.clear();
        self.grouping_errors.clear();
        let anchors: BTreeSet<_> = self.machining_sections.iter().map(|s| s.unit_id).collect();
        let ids: BTreeSet<_> = self
            .machining_sections
            .iter()
            .flat_map(|s| s.boundary_units.iter().copied())
            .collect();
        self.trim_sections.retain(|id| anchors.contains(id));
        self.section_pairs.retain(|(l, r)| {
            anchors.contains(l)
                && anchors.contains(r)
                && !self.trim_sections.contains(l)
                && !self.trim_sections.contains(r)
        });
        let paths: BTreeMap<_, _> = anchors
            .iter()
            .filter_map(|id| self.section_path(*id, display, cam).map(|p| (*id, p)))
            .collect();
        let boundaries: BTreeMap<_, _> = paths
            .iter()
            .map(|(id, path)| (*id, CutBoundary::new(path)))
            .collect();
        let center = self
            .tube_section
            .as_ref()
            .map(|s| [s.center_y, s.center_z])
            .unwrap_or([0.0; 2]);
        for id in &anchors {
            if !paths.contains_key(id) {
                self.grouping_errors
                    .push(format!("断面 #{:08X} 的路径不完整", id.0));
            }
        }
        let paired: BTreeSet<_> = self
            .section_pairs
            .iter()
            .flat_map(|(l, r)| [*l, *r])
            .collect();
        let mut automatic: Vec<_> = self
            .machining_sections
            .iter()
            .filter(|s| !paired.contains(&s.unit_id) && !self.trim_sections.contains(&s.unit_id))
            .map(|s| s.unit_id)
            .collect();
        automatic.sort_by(|l, r| {
            boundaries
                .get(l)
                .map(|b| b.axis_x(center))
                .unwrap_or(0.0)
                .total_cmp(&boundaries.get(r).map(|b| b.axis_x(center)).unwrap_or(0.0))
                .then_with(|| l.cmp(r))
        });
        let mut pairs = self.section_pairs.clone();
        pairs.extend(automatic.chunks_exact(2).map(|p| (p[0], p[1])));
        pairs.sort_by(|(l, _), (r, _)| {
            boundaries
                .get(l)
                .map(|b| b.axis_x(center))
                .unwrap_or(0.0)
                .total_cmp(&boundaries.get(r).map(|b| b.axis_x(center)).unwrap_or(0.0))
        });
        for (left, right) in pairs {
            let (Some(l), Some(r)) = (paths.get(&left), paths.get(&right)) else {
                continue;
            };
            if let Err(error) = check_boundary_pair(l, r) {
                self.grouping_errors.push(format!(
                    "断面 #{:08X}/#{:08X} 无法组成成品段：{error}",
                    left.0, right.0
                ));
            }
            self.groups.push(MachiningGroup {
                id: self.groups.len() as u32,
                x_start: l.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
                x_end: r.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max),
                left_section: Some(left),
                right_section: Some(right),
                units: self
                    .section_for_unit(left)
                    .unwrap()
                    .boundary_units
                    .iter()
                    .chain(&self.section_for_unit(right).unwrap().boundary_units)
                    .copied()
                    .collect(),
                zone_groups: Vec::new(),
            });
        }
        for i in 0..self.groups.len() {
            for j in 0..i {
                let (a, b) = (&self.groups[i], &self.groups[j]);
                let (al, ar, bl, br) = (
                    &boundaries[&a.left_section.unwrap()],
                    &boundaries[&a.right_section.unwrap()],
                    &boundaries[&b.left_section.unwrap()],
                    &boundaries[&b.right_section.unwrap()],
                );
                if al
                    .path
                    .iter()
                    .chain(ar.path)
                    .chain(bl.path)
                    .chain(br.path)
                    .any(|p| {
                        match (
                            al.x_at(p[1], p[2]),
                            ar.x_at(p[1], p[2]),
                            bl.x_at(p[1], p[2]),
                            br.x_at(p[1], p[2]),
                        ) {
                            (Some(a), Some(b), Some(c), Some(d)) => {
                                b.min(d) - a.max(c) > JOIN_TOLERANCE
                            }
                            _ => false,
                        }
                    })
                {
                    self.grouping_errors.push(format!(
                        "成品组 {} 与 {} 重叠，不支持自动共切",
                        j + 1,
                        i + 1
                    ));
                }
            }
        }
        let mut loose: Vec<_> = ids
            .iter()
            .filter(|id| !self.groups.iter().any(|g| g.units.contains(id)))
            .copied()
            .collect();
        for unit in cam.units.iter().filter(|u| !ids.contains(&u.id)) {
            let Some(points) = ordered_unit_points(display, cam, unit.id) else {
                self.grouping_errors.push(format!(
                    "加工单元 #{:016X} 的路径不连续或存在分支，无法从真实端点完整遍历",
                    unit.id.0
                ));
                loose.push(unit.id);
                continue;
            };
            let mut owners = Vec::new();
            let mut partial = Vec::new();
            for group in &self.groups {
                let l = &boundaries[&group.left_section.unwrap()];
                let r = &boundaries[&group.right_section.unwrap()];
                let mut outside = false;
                let mut interior = false;
                let mut maximum_outside = 0.0_f64;
                // Midpoints also check a crossing along a long straight segment, not just source vertices.
                for p in points.iter().copied().chain(
                    points
                        .windows(2)
                        .map(|pair| std::array::from_fn(|i| (pair[0][i] + pair[1][i]) * 0.5)),
                ) {
                    let (Some(left), Some(right)) = (l.x_at(p[1], p[2]), r.x_at(p[1], p[2])) else {
                        outside = true;
                        continue;
                    };
                    let tolerance = l
                        .tolerance
                        .max(r.tolerance)
                        .min(((right - left) * 0.1).max(0.0));
                    let clearance = (p[0] - left).min(right - p[0]);
                    outside |= clearance < -tolerance;
                    interior |= clearance > tolerance;
                    maximum_outside = maximum_outside.max(-clearance);
                }
                if outside && !interior {
                    interior = points
                        .windows(2)
                        .any(|pair| l.segment_enters(r, pair[0], pair[1]));
                }
                if !outside {
                    owners.push((group.id as usize, interior));
                } else if interior {
                    partial.push((group.id, maximum_outside));
                }
            }
            // A unique complete owner wins over another group's boundary contact.
            let strict: Vec<_> = owners.iter().filter(|(_, interior)| *interior).collect();
            let owner = if owners.len() == 1 {
                Some(owners[0].0)
            } else if strict.len() == 1 {
                Some(strict[0].0)
            } else {
                None
            };
            if let Some(owner) = owner {
                self.groups[owner].units.push(unit.id);
            } else {
                if owners.len() > 1 {
                    self.grouping_errors.push(format!(
                        "加工单元 #{:016X} 同时归属多个成品组，请核对端面配对",
                        unit.id.0
                    ));
                } else if let Some((group, amount)) = partial.first() {
                    self.grouping_errors.push(format!("加工单元 #{:016X} 实际跨越成品组 {} 边界（最大超出 {:.4} mm），请核对轮廓或端面配对",unit.id.0,group+1,amount));
                }
                loose.push(unit.id);
            }
        }
        let mut assigned = BTreeSet::new();
        for id in loose {
            if !assigned.insert(id) {
                continue;
            }
            // An unpaired logical end remains one block; other ungrouped units are independent.
            let units = self
                .section_for_unit(id)
                .map(|face| face.boundary_units.clone())
                .unwrap_or_else(|| vec![id]);
            assigned.extend(&units);
            let bounds: Vec<_> = units
                .iter()
                .filter_map(|id| unit_x_bounds(display, cam, *id))
                .collect();
            self.groups.push(MachiningGroup {
                id: self.groups.len() as u32,
                x_start: bounds.iter().map(|b| b.0).fold(f64::INFINITY, f64::min),
                x_end: bounds.iter().map(|b| b.1).fold(f64::NEG_INFINITY, f64::max),
                left_section: None,
                right_section: None,
                units,
                zone_groups: Vec::new(),
            });
        }
        for group in &mut self.groups {
            group.zone_groups = TubeZone::ALL
                .iter()
                .copied()
                .map(|zone| ZoneUnitGroup {
                    zone,
                    units: Vec::new(),
                })
                .collect();
            for id in &group.units {
                let zone = self
                    .zone_profiles
                    .get(id)
                    .and_then(|p| p.owner_zone)
                    .unwrap_or(TubeZone::TopFace);
                group.zone_groups[zone.index()].units.push(*id);
            }
        }
    }

    pub(crate) fn rebuild_plan(&mut self, display: &DisplayData, cam: &CamModel) {
        if self.tube_section.is_none() {
            self.rebuild_without_tube_section(display, cam);
            return;
        }
        self.plan.groups.clear();
        let mut next_order = 1u32;
        let mut groups: Vec<_> = self.groups.iter().collect();
        groups.sort_by(|a, b| a.x_start.total_cmp(&b.x_start).then_with(|| a.id.cmp(&b.id)));
        for group in groups {
            let mut planned = Vec::new();
            if self.lazy_rotation {
                for zone in ordered_zones(self.rotation_direction) {
                    let zone_group = &group.zone_groups[zone.index()];
                    let mut units = zone_group.units.clone();
                    units.sort_by(|left, right| {
                        let left_x = unit_x_center(display, cam, *left).unwrap_or(f64::INFINITY);
                        let right_x = unit_x_center(display, cam, *right).unwrap_or(f64::INFINITY);
                        left_x
                            .partial_cmp(&right_x)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then_with(|| left.cmp(right))
                    });
                    for unit_id in units {
                        if self.machining_sections.iter().any(|s| s.boundary_units.contains(&unit_id)) {
                            continue;
                        }
                        planned.push(PlanUnit {
                            unit_id,
                            zone: zone_group.zone,
                            order: next_order,
                            machining_cut: false,
                            direction: UnitDirection::Forward,
                            start_point: [0.0; 3],
                            end_point: [0.0; 3],
                        });
                        next_order += 1;
                    }
                }
            } else {
                let mut units: Vec<(UnitId, TubeZone)> = Vec::new();
                for zone_group in &group.zone_groups {
                    for unit_id in &zone_group.units {
                        if !self
                            .machining_sections
                            .iter()
                            .any(|s| s.boundary_units.contains(unit_id))
                        {
                            units.push((*unit_id, zone_group.zone));
                        }
                    }
                }
                units.sort_by(|(left_id, left_zone), (right_id, right_zone)| {
                    let left_x = unit_x_bounds(display, cam, *left_id)
                        .map(|(minimum, _)| minimum)
                        .unwrap_or(f64::INFINITY);
                    let right_x = unit_x_bounds(display, cam, *right_id)
                        .map(|(minimum, _)| minimum)
                        .unwrap_or(f64::INFINITY);
                    left_x
                        .partial_cmp(&right_x)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| {
                            zone_rank(*left_zone, self.rotation_direction)
                                .cmp(&zone_rank(*right_zone, self.rotation_direction))
                        })
                        .then_with(|| left_id.cmp(right_id))
                });
                for (unit_id, zone) in units {
                    planned.push(PlanUnit {
                        unit_id,
                        zone,
                        order: next_order,
                        machining_cut: false,
                        direction: UnitDirection::Forward,
                        start_point: [0.0; 3],
                        end_point: [0.0; 3],
                    });
                    next_order += 1;
                }
            }

            let cuts = if let (Some(left), Some(right)) = (group.left_section, group.right_section)
            {
                vec![left, right]
            } else {
                group
                    .units
                    .iter()
                    .filter_map(|id| self.section_for_unit(*id).map(|s| s.unit_id))
                    .collect::<BTreeSet<_>>().into_iter().collect()
            };
            for section_anchor in cuts {
                let members=self.section_for_unit(section_anchor).map(|s|s.boundary_units.clone()).unwrap_or_default();
                let mut boundary_cuts=Vec::new();
                for section_unit in members {
                let zone = self
                    .zone_profiles
                    .get(&section_unit)
                    .and_then(|profile| profile.owner_zone)
                    .unwrap_or(TubeZone::TopFace);
                let cut = PlanUnit {
                    unit_id: section_unit,
                    zone,
                    order: next_order,
                    machining_cut: true,
                    direction: UnitDirection::Forward,
                    start_point: [0.0; 3],
                    end_point: [0.0; 3],
                };
                boundary_cuts.push(cut);
                next_order += 1;
                }
                if group.left_section == Some(section_anchor) {planned.splice(0..0,boundary_cuts);} else {planned.extend(boundary_cuts);}
            }

            if !planned.is_empty() {
                self.plan.groups.push(PlanGroup {
                    group_id: group.id,
                    x_start: group.x_start,
                    x_end: group.x_end,
                    units: planned,
                });
            }
        }
        self.apply_manual_orders();
        self.refresh_plan_entries(display, cam);
    }

    /// Change lazy-rotation / rotation-direction planning policy.
    pub fn set_plan_options(
        &mut self,
        lazy_rotation: bool,
        rotation_direction: RotationDirection,
        display: &DisplayData,
        cam: &CamModel,
    ) -> bool {
        if self.lazy_rotation == lazy_rotation && self.rotation_direction == rotation_direction {
            return false;
        }
        self.lazy_rotation = lazy_rotation;
        self.rotation_direction = rotation_direction;
        self.rebuild_plan(display, cam);
        true
    }

    pub fn edit_execution_order(
        &mut self,
        edit: OrderEdit,
        display: &DisplayData,
        cam: &CamModel,
    ) -> bool {
        let current: Vec<_> = self.plan.units().map(|unit| unit.unit_id).collect();
        let mut order = current.clone();
        match edit {
            OrderEdit::Move {
                units,
                target,
                after,
            } => {
                if units.contains(&target) {
                    return false;
                }
                let moved: Vec<_> = order
                    .iter()
                    .copied()
                    .filter(|id| units.contains(id))
                    .collect();
                order.retain(|id| !units.contains(id));
                let Some(index) = order.iter().position(|&id| id == target) else {
                    return false;
                };
                let insert = index + usize::from(after);
                order.splice(insert..insert, moved);
            }
            OrderEdit::Prioritize { units, clicked } => {
                let selected: BTreeSet<_> = current
                    .iter()
                    .copied()
                    .filter(|id| units.contains(id))
                    .collect();
                let mut clicked_set = BTreeSet::new();
                let clicked: Vec<_> = clicked
                    .into_iter()
                    .filter(|id| selected.contains(id) && clicked_set.insert(*id))
                    .collect();
                let remaining = current
                    .iter()
                    .copied()
                    .filter(|id| selected.contains(id) && !clicked_set.contains(id));
                for (slot, id) in order
                    .iter_mut()
                    .filter(|id| selected.contains(id))
                    .zip(clicked.into_iter().chain(remaining))
                {
                    *slot = id;
                }
            }
        }
        if order == current {
            return false;
        }
        self.execution_order = order;
        self.manual_orders.clear();
        self.apply_execution_order();
        self.refresh_plan_entries(display, cam);
        true
    }

    fn refresh_plan_entries(&mut self, display: &DisplayData, cam: &CamModel) {
        let first_section_id = self
            .plan
            .groups
            .iter()
            .flat_map(|g| &g.units)
            .find(|u| u.machining_cut)
            .map(|u| u.unit_id);
        let last_section_id = self
            .plan
            .groups
            .iter()
            .flat_map(|g| &g.units)
            .rfind(|u| u.machining_cut)
            .map(|u| u.unit_id);
        let mut previous_end = None;
        let mut previous_direction = None;
        let mut previous_zone = None;
        let mut order = 1;
        for group in &mut self.plan.groups {
            if self.lazy_rotation {
                previous_end = None;
                previous_direction = None;
                previous_zone = None;
            }
            for unit in &mut group.units {
                unit.order = order;
                order += 1;
                let entry = if let Some(section) = &self.tube_section {
                    if unit.machining_cut && cam.unit(unit.unit_id).is_some_and(|u|u.closed) {
                        choose_section_entry(
                            display,
                            cam,
                            section,
                            unit,
                            previous_end,
                            previous_direction,
                            previous_zone,
                            self.machine_start,
                            first_section_id == Some(unit.unit_id),
                            last_section_id == Some(unit.unit_id),
                        )
                        .or_else(|| choose_unit_direction(display, cam, unit.unit_id, previous_end))
                    } else {
                        choose_unit_entry(
                            display,
                            cam,
                            section,
                            unit.unit_id,
                            unit.zone,
                            self.lazy_rotation,
                            self.rotation_direction,
                        )
                    }
                } else {
                    choose_unit_direction(display, cam, unit.unit_id, previous_end)
                };
                let entry = entry.and_then(|entry| {
                    if let Some(choice) = self.path_overrides.get(&unit.unit_id) {
                        let path = ordered_unit_points(display,cam,unit.unit_id)?;
                        crate::cam_manual::entry(choice,&path,cam.unit(unit.unit_id)?.closed,entry)
                    } else { Some(entry) }
                });
                if let Some((direction, start, end)) = entry {
                    unit.direction = direction;
                    unit.start_point = start;
                    unit.end_point = end;
                    previous_end = Some(end);
                    previous_direction =
                        unit_exit_direction(display, cam, unit.unit_id, direction, start);
                }
                previous_zone = Some(unit.zone);
            }
        }
    }
}

/// Cache a true planar boundary once. Nearest-YZ interpolation is only a fallback for bent ends.
struct CutBoundary<'a> {
    path: &'a [[f64; 3]],
    plane: Option<crate::cam_end::Plane>,
    tolerance: f64,
}

impl<'a> CutBoundary<'a> {
    fn new(path: &'a [[f64; 3]]) -> Self {
        let plane = crate::cam_end::Plane::fit(path).ok().filter(|plane| {
            path.iter()
                .all(|p| (plane.x(p[1], p[2]) - p[0]).abs() <= JOIN_TOLERANCE)
        });
        let slope = plane
            .map(|p| p.slopes[0].hypot(p.slopes[1]))
            .unwrap_or_else(|| {
                path.windows(2)
                    .filter_map(|p| {
                        let distance = (p[1][1] - p[0][1]).hypot(p[1][2] - p[0][2]);
                        (distance > 1e-9).then(|| (p[1][0] - p[0][0]).abs() / distance)
                    })
                    .fold(0.0, f64::max)
            });
        Self {
            path,
            plane,
            tolerance: JOIN_TOLERANCE + cad_core::curves::Sampling::default().chord * (1.0 + slope),
        }
    }
    fn axis_x(&self, center: [f64; 2]) -> f64 {
        if let Some(plane) = self.plane {
            return plane.x(center[0], center[1]);
        }
        let (sum, length) = self.path.windows(2).fold((0.0, 0.0), |(sum, length), p| {
            let d = distance3(p[0], p[1]);
            (sum + (p[0][0] + p[1][0]) * 0.5 * d, length + d)
        });
        if length > 1e-9 {
            sum / length
        } else {
            self.path.first().map(|p| p[0]).unwrap_or(0.0)
        }
    }
    // Planar boundaries permit exact clipping of long segments whose endpoints both lie outside.
    fn segment_enters(&self, right: &Self, a: [f64; 3], b: [f64; 3]) -> bool {
        let (Some(left), Some(right_plane)) = (self.plane, right.plane) else {
            return false;
        };
        let margins = |p: [f64; 3]| [p[0] - left.x(p[1], p[2]), right_plane.x(p[1], p[2]) - p[0]];
        let (a, b) = (margins(a), margins(b));
        let tolerance = self
            .tolerance
            .max(right.tolerance)
            .min(((a[0] + a[1]).min(b[0] + b[1]) * 0.1).max(0.0));
        let (mut start, mut end) = (0.0_f64, 1.0_f64);
        for i in 0..2 {
            let slope = b[i] - a[i];
            if slope.abs() < 1e-12 {
                if a[i] <= tolerance {
                    return false;
                }
            } else if slope > 0.0 {
                start = start.max((tolerance - a[i]) / slope);
            } else {
                end = end.min((tolerance - a[i]) / slope);
            }
        }
        end - start > 1e-9
    }
    fn x_at(&self, y: f64, z: f64) -> Option<f64> {
        if let Some(plane) = self.plane {
            return Some(plane.x(y, z));
        }
        let path = self.path;
        if path.len() < 2 {
            return None;
        }
        let mut best = None;
        for i in 0..path.len() {
            let (a, b) = (path[i], path[(i + 1) % path.len()]);
            let (dy, dz) = (b[1] - a[1], b[2] - a[2]);
            let length = dy * dy + dz * dz;
            if length <= 1.0e-18 {
                continue;
            }
            let t = (((y - a[1]) * dy + (z - a[2]) * dz) / length).clamp(0.0, 1.0);
            let distance = (y - a[1] - t * dy).hypot(z - a[2] - t * dz);
            if best.is_none_or(|(d, _)| distance < d) {
                best = Some((distance, a[0] + t * (b[0] - a[0])));
            }
        }
        best.map(|(_, x)| x)
    }
}

pub fn check_boundary_pair(left: &[[f64; 3]], right: &[[f64; 3]]) -> Result<(), String> {
    if left.len() < 3 || right.len() < 3 {
        return Err("断面采样不足".to_string());
    }
    let l = CutBoundary::new(left);
    let r = CutBoundary::new(right);
    for p in left.iter().chain(right) {
        match (l.x_at(p[1], p[2]), r.x_at(p[1], p[2])) {
            (Some(l), Some(r)) if l.is_finite() && r.is_finite() && r - l > JOIN_TOLERANCE => {}
            _ => return Err("左右断面顺序颠倒、相交或间距不足".to_string()),
        }
    }
    Ok(())
}

fn recognition_closed_path(
    unit: &crate::cam::MachiningUnit,
    points: &[[f64; 3]],
    tolerance: f64,
) -> bool {
    unit.closed
        || tolerance > 0.0
            && points
                .first()
                .zip(points.last())
                .is_some_and(|(a, b)| distance3(*a, *b) <= tolerance + 1e-9)
}

pub fn detect_tube_candidates(
    display: &DisplayData,
    cam: &CamModel,
    close_tolerance: f64,
) -> Vec<TubeCandidate> {
    // Recognition may close a small end gap; the machining unit and its cutting path remain open.
    let closed_units: std::collections::BTreeSet<UnitId> = cam
        .units
        .iter()
        .filter(|unit| {
            unit.closed
                || ordered_unit_points(display, cam, unit.id)
                    .is_some_and(|points| recognition_closed_path(unit, &points, close_tolerance))
        })
        .map(|unit| unit.id)
        .collect();
    let mut points = Vec::new();
    for path in &display.paths {
        if !cam
            .unit_for_entity(path.entity_id)
            .map(|unit_id| closed_units.contains(&unit_id))
            .unwrap_or(false)
        {
            continue;
        }
        for point in &path.points {
            points.push((point[1], point[2]));
        }
    }
    if points.len() < 8 {
        return Vec::new();
    }

    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for (y, z) in &points {
        min_y = min_y.min(*y);
        max_y = max_y.max(*y);
        min_z = min_z.min(*z);
        max_z = max_z.max(*z);
    }
    let size_y = max_y - min_y;
    let size_z = max_z - min_z;
    if size_y <= JOIN_TOLERANCE || size_z <= JOIN_TOLERANCE {
        return Vec::new();
    }
    let center_y = (min_y + max_y) * 0.5;
    let center_z = (min_z + max_z) * 0.5;
    let radius = estimate_corner_radius(&points, center_y, center_z, size_y, size_z);

    let mut candidates = vec![TubeCandidate {
        center_y,
        center_z,
        size_y,
        size_z,
        radius,
        score: 1.0,
    }];
    candidates.sort_by(|left, right| {
        right
            .score
            .partial_cmp(&left.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    candidates
}

fn estimate_corner_radius(
    points: &[(f64, f64)],
    center_y: f64,
    center_z: f64,
    size_y: f64,
    size_z: f64,
) -> f64 {
    let half_y = size_y * 0.5;
    let half_z = size_z * 0.5;
    let corner_points = [
        (center_y + half_y, center_z + half_z),
        (center_y + half_y, center_z - half_z),
        (center_y - half_y, center_z - half_z),
        (center_y - half_y, center_z + half_z),
    ];
    let mut estimates = Vec::new();
    for (corner_y, corner_z) in corner_points {
        let mut nearest = f64::INFINITY;
        for (y, z) in points {
            if (y - corner_y).abs() <= half_y && (z - corner_z).abs() <= half_z {
                let distance = (y - corner_y).hypot(z - corner_z);
                nearest = nearest.min(distance);
            }
        }
        if nearest.is_finite() {
            estimates.push(nearest / (std::f64::consts::SQRT_2 - 1.0));
        }
    }
    if estimates.is_empty() {
        0.0
    } else {
        let average = estimates.iter().sum::<f64>() / estimates.len() as f64;
        average.clamp(0.0, half_y.min(half_z) * 0.49)
    }
}

pub fn detect_machining_candidates(
    display: &DisplayData,
    cam: &CamModel,
    section: &TubeSection,
    close_tolerance: f64,
) -> Vec<MachiningSectionCandidate> {
    let boundary = section.boundary();
    let mut candidates = Vec::new();
    for unit in &cam.units {
        let Some(mut points) = ordered_unit_points(display, cam, unit.id) else {
            continue;
        };
        if points.len() < 3 || !recognition_closed_path(unit, &points, close_tolerance) {
            continue;
        }
        if !unit.closed {
            points.push(points[0]);
        } // Recognition-only closing segment, never a cutting move.
        let mut x_min = f64::INFINITY;
        let mut x_max = f64::NEG_INFINITY;
        let mut previous_perimeter: Option<f64> = None;
        let mut total_travel = 0.0;
        let mut max_deviation: f64 = 0.0;
        let mut bins = [false; BOUNDARY_BINS];
        let mut zone_mask = [false; 16];
        let mut valid = true;

        for point in &points {
            x_min = x_min.min(point[0]);
            x_max = x_max.max(point[0]);
            let local_y = point[1] - section.center_y;
            let local_z = point[2] - section.center_z;
            let Some((perimeter, deviation, zone)) = boundary.nearest(local_y, local_z) else {
                valid = false;
                break;
            };
            if deviation > SURFACE_TOLERANCE {
                valid = false;
                break;
            }
            max_deviation = max_deviation.max(deviation);
            zone_mask[zone.index()] = true;
            bins[((perimeter / boundary.perimeter).clamp(0.0, 1.0) * (BOUNDARY_BINS - 1) as f64)
                as usize] = true;
            if let Some(previous) = previous_perimeter {
                let mut delta = perimeter - previous;
                if delta > boundary.perimeter * 0.5 {
                    delta -= boundary.perimeter;
                } else if delta < -boundary.perimeter * 0.5 {
                    delta += boundary.perimeter;
                }
                total_travel += delta;
                mark_travel_bins(&mut bins, previous, delta, boundary.perimeter);
            }
            previous_perimeter = Some(perimeter);
        }

        if !valid {
            continue;
        }
        let winding = (total_travel / boundary.perimeter).round() as i32;
        if winding.abs() != 1 {
            continue;
        }
        let coverage_gap_bins = maximum_coverage_gap(&bins);
        if coverage_gap_bins > 3 {
            continue;
        }
        candidates.push(MachiningSectionCandidate {
            unit_id: unit.id,
            x_min,
            x_max,
            winding,
            maximum_deviation: max_deviation,
            coverage_gap_bins,
            zone_mask,
        });
    }
    candidates.sort_by(|left, right| {
        left.x_min
            .partial_cmp(&right.x_min)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    candidates
}

fn mark_travel_bins(bins: &mut [bool; BOUNDARY_BINS], start: f64, delta: f64, perimeter: f64) {
    if perimeter <= f64::EPSILON {
        return;
    }
    let steps = ((delta.abs() / perimeter) * BOUNDARY_BINS as f64 * 2.0).ceil() as usize;
    for step in 0..=steps.max(1) {
        let t = step as f64 / steps.max(1) as f64;
        let position = (start + delta * t).rem_euclid(perimeter);
        let index = ((position / perimeter) * (BOUNDARY_BINS - 1) as f64) as usize;
        bins[index.min(BOUNDARY_BINS - 1)] = true;
    }
}

fn maximum_coverage_gap(bins: &[bool; BOUNDARY_BINS]) -> usize {
    let mut first = None;
    let mut last = None;
    for (index, hit) in bins.iter().enumerate() {
        if *hit {
            first.get_or_insert(index);
            last = Some(index);
        }
    }
    let (Some(first), Some(last)) = (first, last) else {
        return BOUNDARY_BINS;
    };
    let mut gap = 0;
    let mut current = 0;
    for index in 0..BOUNDARY_BINS {
        if bins[index] {
            current = 0;
        } else {
            current += 1;
            gap = gap.max(current);
        }
    }
    // Circular gap across the end/start boundary.
    let mut leading = 0;
    for hit in bins.iter() {
        if *hit {
            break;
        }
        leading += 1;
    }
    let mut trailing = 0;
    for hit in bins.iter().rev() {
        if *hit {
            break;
        }
        trailing += 1;
    }
    gap.max(leading + trailing)
        .max(BOUNDARY_BINS - (last - first + 1))
}

pub(crate) fn ordered_unit_points(
    display: &DisplayData,
    cam: &CamModel,
    unit_id: UnitId,
) -> Option<Vec<[f64; 3]>> {
    let unit = cam.unit(unit_id)?;
    let paths: Vec<_> = display
        .paths
        .iter()
        .filter(|path| cam.unit_for_entity(path.entity_id) == Some(unit_id))
        .collect();
    if paths.is_empty() || paths.iter().any(|path| path.points.len() < 2) {
        return None;
    }
    let endpoints: Vec<_> = paths
        .iter()
        .map(|path| {
            let point = |p: [f64; 3]| cad_core::model::Point3::new(p[0], p[1], p[2]);
            (point(path.points[0]), point(*path.points.last().unwrap()))
        })
        .collect();
    let traversal = crate::cam::ordered_edges(&endpoints, unit.closed)?;
    let mut ordered = Vec::new();
    for (index, reverse) in traversal {
        let points = &paths[index].points;
        let skip = usize::from(!ordered.is_empty());
        if reverse {
            ordered.extend(points.iter().rev().skip(skip).copied());
        } else {
            ordered.extend(points.iter().skip(skip).copied());
        }
    }
    Some(ordered)
}

fn choose_unit_direction(
    display: &DisplayData,
    cam: &CamModel,
    unit_id: UnitId,
    previous_end: Option<[f64; 3]>,
) -> Option<(UnitDirection, [f64; 3], [f64; 3])> {
    let path = ordered_unit_points(display, cam, unit_id)?;
    let start = *path.first()?;
    let end = *path.last()?;
    if let Some(previous_end) = previous_end {
        if distance3(previous_end, end) < distance3(previous_end, start) {
            return Some((UnitDirection::Reverse, end, start));
        }
    }
    Some((UnitDirection::Forward, start, end))
}

pub fn oriented_unit_path(
    display: &DisplayData,
    cam: &CamModel,
    unit_id: UnitId,
    direction: UnitDirection,
) -> Option<Vec<[f64; 3]>> {
    oriented_unit_path_from(display, cam, unit_id, direction, None)
}

pub fn oriented_unit_path_from(
    display: &DisplayData,
    cam: &CamModel,
    unit_id: UnitId,
    direction: UnitDirection,
    start_point: Option<[f64; 3]>,
) -> Option<Vec<[f64; 3]>> {
    let mut path = ordered_unit_points(display, cam, unit_id)?;
    let closed = cam
        .unit(unit_id)
        .map(|machining_unit| machining_unit.closed)
        .unwrap_or(false);
    if direction == UnitDirection::Reverse {
        path.reverse();
    }
    if closed {
        if path.len() >= 2 && distance3(path[0], *path.last()?) > 1.0e-9 {
            path.push(path[0]);
        }
        if let Some(start) = start_point {
            let span = path.len().saturating_sub(1);
            if span > 0 {
                let (index, point) = path.windows(2).enumerate().map(|(i,pair)| {
                    (i,crate::cam_manual::on_segment(pair[0],pair[1],start))
                }).min_by(|(_,a),(_,b)| distance3(*a,start).total_cmp(&distance3(*b,start)))?;
                let mut rotated = vec![point];
                for p in path[index+1..span].iter().chain(&path[..=index]).chain(std::iter::once(&point)) {
                    if distance3(*rotated.last()?,*p)>1e-10 { rotated.push(*p); }
                }
                path = rotated;
            }
        }
    }
    Some(path)
}

fn entry_score(
    start: [f64; 3],
    tangent_point: [f64; 3],
    previous_end: Option<[f64; 3]>,
    previous_direction: Option<[f64; 3]>,
) -> Option<(f64, f64, f64)> {
    let previous_end = previous_end?;
    let approach = [
        start[0] - previous_end[0],
        start[1] - previous_end[1],
        start[2] - previous_end[2],
    ];
    let tangent = [
        tangent_point[0] - start[0],
        tangent_point[1] - start[1],
        tangent_point[2] - start[2],
    ];
    let approach_length = vector_length(approach);
    let tangent_length = vector_length(tangent);
    if approach_length <= 1.0e-9 || tangent_length <= 1.0e-9 {
        return None;
    }
    let approach_cos =
        (approach[0] * tangent[0] + approach[1] * tangent[1] + approach[2] * tangent[2])
            / (approach_length * tangent_length);
    let previous_angle = previous_direction
        .map(|previous_direction| {
            let length = vector_length(previous_direction);
            if length <= 1.0e-9 {
                return 0.0;
            }
            let cosine = (approach[0] * previous_direction[0]
                + approach[1] * previous_direction[1]
                + approach[2] * previous_direction[2])
                / (approach_length * length);
            cosine.clamp(-1.0, 1.0).acos()
        })
        .unwrap_or(0.0);
    let distance = approach_length;
    Some((
        previous_angle,
        approach_cos.clamp(-1.0, 1.0).acos(),
        distance,
    ))
}

fn entry_obtuse(previous_angle: f64, tangent_angle: f64) -> f64 {
    let limit = std::f64::consts::FRAC_PI_2 + 1.0e-6;
    if previous_angle > limit || tangent_angle > limit {
        1.0
    } else {
        0.0
    }
}

fn better_entry(
    candidate: (f64, f64, f64, f64, f64),
    current: Option<(f64, f64, f64, f64, f64)>,
) -> bool {
    let Some((
        current_obtuse,
        current_prev_angle,
        current_tangent_angle,
        current_a_change,
        current_distance,
    )) = current
    else {
        return true;
    };
    if candidate.0 < current_obtuse - 1.0e-9 {
        return true;
    }
    if (candidate.0 - current_obtuse).abs() > 1.0e-9 {
        return false;
    }
    if candidate.1 < current_prev_angle - ENTRY_ANGLE_TOLERANCE {
        return true;
    }
    if (candidate.1 - current_prev_angle).abs() > ENTRY_ANGLE_TOLERANCE {
        return false;
    }
    if candidate.2 < current_tangent_angle - ENTRY_ANGLE_TOLERANCE {
        return true;
    }
    if (candidate.2 - current_tangent_angle).abs() > ENTRY_ANGLE_TOLERANCE {
        return false;
    }
    if candidate.3 < current_a_change - 1.0e-9 {
        return true;
    }
    (candidate.3 - current_a_change).abs() <= 1.0e-9 && candidate.4 < current_distance
}

fn zone_local_vertical(zone: TubeZone) -> [f64; 2] {
    // Local north is +Y after rotating this zone to its upward cutting pose.
    match zone {
        TubeZone::TopFace | TubeZone::TopToTopRightBoundary | TubeZone::TopLeftToTopBoundary => {
            [1.0, 0.0]
        }
        TubeZone::RightFace
        | TubeZone::TopRightToRightBoundary
        | TubeZone::RightToBottomRightBoundary => [0.0, -1.0],
        TubeZone::BottomFace
        | TubeZone::BottomRightToBottomBoundary
        | TubeZone::BottomToBottomLeftBoundary => [-1.0, 0.0],
        TubeZone::LeftFace
        | TubeZone::BottomLeftToLeftBoundary
        | TubeZone::LeftToTopLeftBoundary => [0.0, 1.0],
        TubeZone::TopRightCorner => [1.0, -1.0],
        TubeZone::BottomRightCorner => [-1.0, -1.0],
        TubeZone::BottomLeftCorner => [-1.0, 1.0],
        TubeZone::TopLeftCorner => [1.0, 1.0],
    }
}

fn zone_is_compatible(candidate: TubeZone, desired: TubeZone) -> bool {
    if candidate == desired {
        return true;
    }
    match desired {
        TubeZone::TopFace => matches!(
            candidate,
            TubeZone::TopToTopRightBoundary
                | TubeZone::TopLeftToTopBoundary
                | TubeZone::TopLeftCorner
                | TubeZone::TopRightCorner
        ),
        TubeZone::RightFace => matches!(
            candidate,
            TubeZone::TopRightToRightBoundary
                | TubeZone::RightToBottomRightBoundary
                | TubeZone::TopRightCorner
                | TubeZone::BottomRightCorner
        ),
        TubeZone::BottomFace => matches!(
            candidate,
            TubeZone::BottomRightToBottomBoundary
                | TubeZone::BottomToBottomLeftBoundary
                | TubeZone::BottomRightCorner
                | TubeZone::BottomLeftCorner
        ),
        TubeZone::LeftFace => matches!(
            candidate,
            TubeZone::BottomLeftToLeftBoundary
                | TubeZone::LeftToTopLeftBoundary
                | TubeZone::TopLeftCorner
                | TubeZone::BottomLeftCorner
        ),
        _ => false,
    }
}

fn on_zone_face_plane(zone: TubeZone, point: [f64; 3], section: &TubeSection) -> bool {
    let tolerance = 0.05;
    match zone {
        TubeZone::TopFace => (point[2] - (section.center_z + section.half_z())).abs() <= tolerance,
        TubeZone::BottomFace => {
            (point[2] - (section.center_z - section.half_z())).abs() <= tolerance
        }
        TubeZone::LeftFace => (point[1] - (section.center_y - section.half_y())).abs() <= tolerance,
        TubeZone::RightFace => {
            (point[1] - (section.center_y + section.half_y())).abs() <= tolerance
        }
        _ => false,
    }
}

fn choose_section_entry(
    display: &DisplayData,
    cam: &CamModel,
    section: &TubeSection,
    unit: &PlanUnit,
    previous_end: Option<[f64; 3]>,
    previous_direction: Option<[f64; 3]>,
    previous_zone: Option<TubeZone>,
    machine_start: [f64; 3],
    first_unit: bool,
    last_unit: bool,
) -> Option<(UnitDirection, [f64; 3], [f64; 3])> {
    let path = ordered_unit_points(display, cam, unit.unit_id)?;
    if path.len() < 2 {
        return None;
    }
    let closed = cam
        .unit(unit.unit_id)
        .map(|machining_unit| machining_unit.closed)
        .unwrap_or(false);
    let span = if closed {
        path.len().saturating_sub(1)
    } else {
        path.len()
    };
    if span < 2 {
        return None;
    }
    if first_unit {
        // The first machining section starts on the tube top surface.
        let collect = |predicate: &dyn Fn(usize) -> bool| -> Vec<usize> {
            if closed {
                (0..span).filter(|index| predicate(*index)).collect()
            } else {
                [0usize, path.len() - 1]
                    .into_iter()
                    .filter(|index| predicate(*index))
                    .collect()
            }
        };
        let mut candidate_indices =
            collect(&|index| on_zone_face_plane(TubeZone::TopFace, path[index], section));
        if candidate_indices.is_empty() {
            candidate_indices = collect(&|index| {
                section
                    .zone_for_point(path[index])
                    .map(|point_zone| zone_is_compatible(point_zone, TubeZone::TopFace))
                    .unwrap_or(false)
            });
        }
        let index = candidate_indices.into_iter().min_by(|left, right| {
            distance3(path[*left], machine_start)
                .partial_cmp(&distance3(path[*right], machine_start))
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let start = path[index];
        let direction = if closed {
            let forward = path[(index + 1) % span];
            let reverse = path[(index + span - 1) % span];
            if reverse[0] - start[0] > forward[0] - start[0] + 1.0e-9 {
                UnitDirection::Reverse
            } else {
                UnitDirection::Forward
            }
        } else if index == 0 {
            UnitDirection::Forward
        } else {
            UnitDirection::Reverse
        };
        let end = if closed {
            start
        } else if direction == UnitDirection::Forward {
            path[path.len() - 1]
        } else {
            path[0]
        };
        return Some((direction, start, end));
    }
    if last_unit {
        let previous_zone = previous_zone?;
        let collect = |predicate: &dyn Fn(usize) -> bool| -> Vec<usize> {
            if closed {
                (0..span).filter(|index| predicate(*index)).collect()
            } else {
                [0usize, path.len() - 1]
                    .into_iter()
                    .filter(|index| predicate(*index))
                    .collect()
            }
        };
        let mut candidate_indices =
            collect(&|index| on_zone_face_plane(previous_zone, path[index], section));
        if candidate_indices.is_empty() {
            candidate_indices =
                collect(&|index| section.zone_for_point(path[index]) == Some(previous_zone));
        }
        if candidate_indices.is_empty() {
            candidate_indices = collect(&|index| {
                section
                    .zone_for_point(path[index])
                    .map(|point_zone| zone_is_compatible(point_zone, previous_zone))
                    .unwrap_or(false)
            });
        }
        let mut best: Option<(f64, f64, f64, f64, f64, UnitDirection, [f64; 3], [f64; 3])> = None;
        for index in candidate_indices {
            let start = path[index];
            let directions: &[UnitDirection] = if closed {
                &[UnitDirection::Forward, UnitDirection::Reverse]
            } else if index == 0 {
                &[UnitDirection::Forward]
            } else {
                &[UnitDirection::Reverse]
            };
            for direction in directions {
                let tangent_point = if closed {
                    match direction {
                        UnitDirection::Forward => path[(index + 1) % span],
                        UnitDirection::Reverse => path[(index + span - 1) % span],
                    }
                } else if index == 0 {
                    path[1]
                } else {
                    path[path.len() - 2]
                };
                let Some((previous_angle, tangent_angle, distance)) =
                    entry_score(start, tangent_point, previous_end, previous_direction)
                else {
                    continue;
                };
                let end = if closed {
                    start
                } else if *direction == UnitDirection::Forward {
                    path[path.len() - 1]
                } else {
                    path[0]
                };
                let candidate = (
                    entry_obtuse(previous_angle, tangent_angle),
                    previous_angle,
                    tangent_angle,
                    0.0,
                    distance,
                    *direction,
                    start,
                    end,
                );
                if better_entry(
                    (
                        candidate.0,
                        candidate.1,
                        candidate.2,
                        candidate.3,
                        candidate.4,
                    ),
                    best.map(|current| (current.0, current.1, current.2, current.3, current.4)),
                ) {
                    best = Some(candidate);
                }
            }
        }
        if let Some((_, _, _, _, _, direction, start, end)) = best {
            return Some((direction, start, end));
        }
    }
    None
}

fn choose_unit_entry(
    display: &DisplayData,
    cam: &CamModel,
    section: &TubeSection,
    unit_id: UnitId,
    zone: TubeZone,
    lazy_rotation: bool,
    rotation_direction: RotationDirection,
) -> Option<(UnitDirection, [f64; 3], [f64; 3])> {
    let path = ordered_unit_points(display, cam, unit_id)?;
    if path.len() < 2 {
        return None;
    }
    let closed = cam.unit(unit_id)?.closed;
    let span = if closed && distance3(path[0], *path.last()?) <= 1.0e-9 {
        path.len() - 1
    } else {
        path.len()
    };
    if span < 2 {
        return None;
    }
    let north = zone_local_vertical(zone);
    let height = |point: [f64; 3]| point[1] * north[0] + point[2] * north[1];
    let pole = |index: usize| {
        if lazy_rotation {
            height(path[index])
        } else {
            path[index][0]
        }
    };
    // An open stroke may only start at an endpoint; never drop its other half.
    let candidates: Vec<usize> = if closed {
        (0..span).collect()
    } else {
        vec![0, path.len() - 1]
    };
    let maximum = candidates
        .iter()
        .map(|index| pole(*index))
        .fold(f64::NEG_INFINITY, f64::max);
    let minimum = candidates
        .iter()
        .map(|index| pole(*index))
        .fold(f64::INFINITY, f64::min);
    let in_zone = |index: usize| section.zone_for_point(path[index]) == Some(zone);
    let mut eligible: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|index| in_zone(*index) && (pole(*index) - maximum).abs() <= 1.0e-7)
        .collect();
    if eligible.is_empty() && lazy_rotation {
        eligible = candidates
            .iter()
            .copied()
            .filter(|index| in_zone(*index) && (pole(*index) - minimum).abs() <= 1.0e-7)
            .collect();
    }
    if eligible.is_empty() {
        eligible = candidates
            .iter()
            .copied()
            .filter(|index| in_zone(*index))
            .collect();
    }
    if eligible.is_empty() {
        eligible = candidates;
    }
    let index = eligible.into_iter().max_by(|left, right| {
        pole(*left)
            .total_cmp(&pole(*right))
            .then_with(|| path[*left][0].total_cmp(&path[*right][0]))
            .then_with(|| height(path[*left]).total_cmp(&height(path[*right])))
    })?;
    let start = path[index];
    let direction = if closed {
        let forward = path[(index + 1) % span];
        let reverse = path[(index + span - 1) % span];
        let score = |point: [f64; 3]| {
            let length = distance3(start, point);
            if length <= 1.0e-9 {
                return f64::NEG_INFINITY;
            }
            if lazy_rotation {
                (point[0] - start[0]) / length
            } else {
                let sign = if rotation_direction == RotationDirection::CounterClockwise {
                    1.0
                } else {
                    -1.0
                };
                sign * (height(point) - height(start)) / length
            }
        };
        if score(reverse) > score(forward) + 1.0e-9 {
            UnitDirection::Reverse
        } else {
            UnitDirection::Forward
        }
    } else if index == 0 {
        UnitDirection::Forward
    } else {
        UnitDirection::Reverse
    };
    let end = if closed {
        start
    } else if direction == UnitDirection::Forward {
        *path.last()?
    } else {
        path[0]
    };
    Some((direction, start, end))
}

fn unit_exit_direction(
    display: &DisplayData,
    cam: &CamModel,
    unit_id: UnitId,
    direction: UnitDirection,
    start_point: [f64; 3],
) -> Option<[f64; 3]> {
    let path = oriented_unit_path_from(display, cam, unit_id, direction, Some(start_point))?;
    if path.len() < 2 {
        return None;
    }
    let last = path[path.len() - 1];
    let previous = path[path.len() - 2];
    let vector = [
        last[0] - previous[0],
        last[1] - previous[1],
        last[2] - previous[2],
    ];
    let length = vector_length(vector);
    (length > 1.0e-9).then(|| [vector[0] / length, vector[1] / length, vector[2] / length])
}

fn vector_length(vector: [f64; 3]) -> f64 {
    (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt()
}

fn ordered_zones(direction: RotationDirection) -> Vec<TubeZone> {
    match direction {
        RotationDirection::CounterClockwise => TubeZone::ALL.to_vec(),
        RotationDirection::Clockwise => std::iter::once(TubeZone::ALL[0])
            .chain(TubeZone::ALL[1..].iter().rev().copied())
            .collect(),
    }
}

fn zone_rank(zone: TubeZone, direction: RotationDirection) -> usize {
    match direction {
        RotationDirection::CounterClockwise => zone.index(),
        RotationDirection::Clockwise => {
            if zone.index() == 0 {
                0
            } else {
                TubeZone::ALL.len() - zone.index()
            }
        }
    }
}

fn unit_x_bounds(display: &DisplayData, cam: &CamModel, unit_id: UnitId) -> Option<(f64, f64)> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for path in &display.paths {
        if cam.unit_for_entity(path.entity_id) != Some(unit_id) {
            continue;
        }
        for point in &path.points {
            min_x = min_x.min(point[0]);
            max_x = max_x.max(point[0]);
        }
    }
    (min_x.is_finite() && max_x.is_finite()).then_some((min_x, max_x))
}

fn unit_x_center(display: &DisplayData, cam: &CamModel, unit_id: UnitId) -> Option<f64> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for path in &display.paths {
        if cam.unit_for_entity(path.entity_id) != Some(unit_id) {
            continue;
        }
        for point in &path.points {
            min_x = min_x.min(point[0]);
            max_x = max_x.max(point[0]);
        }
    }
    if min_x.is_finite() {
        Some((min_x + max_x) * 0.5)
    } else {
        None
    }
}

pub fn classify_units(
    display: &DisplayData,
    cam: &CamModel,
    section: &TubeSection,
) -> BTreeMap<UnitId, UnitZoneProfile> {
    let boundary = section.boundary();
    let mut profiles = BTreeMap::new();
    for unit in &cam.units {
        let mut zone_lengths = [0.0; 16];
        let mut touched_zones = [false; 16];
        let mut has_data = false;
        for path in &display.paths {
            if cam.unit_for_entity(path.entity_id) != Some(unit.id) {
                continue;
            }
            for pair in path.points.windows(2) {
                let mut previous: Option<(f64, TubeZone)> = None;
                const PROJECTION_STEPS: usize = 6;
                for step in 0..=PROJECTION_STEPS {
                    let t = step as f64 / PROJECTION_STEPS as f64;
                    let y = pair[0][1] + (pair[1][1] - pair[0][1]) * t;
                    let z = pair[0][2] + (pair[1][2] - pair[0][2]) * t;
                    let Some((perimeter, _, zone)) =
                        boundary.nearest(y - section.center_y, z - section.center_z)
                    else {
                        continue;
                    };
                    touched_zones[zone.index()] = true;
                    has_data = true;
                    if let Some((previous_perimeter, previous_zone)) = previous {
                        let mut delta = perimeter - previous_perimeter;
                        if delta > boundary.perimeter * 0.5 {
                            delta -= boundary.perimeter;
                        } else if delta < -boundary.perimeter * 0.5 {
                            delta += boundary.perimeter;
                        }
                        zone_lengths[previous_zone.index()] += delta.abs();
                    }
                    previous = Some((perimeter, zone));
                }
            }
        }
        if !has_data {
            continue;
        }
        let owner_zone = TubeZone::ALL.iter().copied().max_by(|left, right| {
            zone_lengths[left.index()]
                .partial_cmp(&zone_lengths[right.index()])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        profiles.insert(
            unit.id,
            UnitZoneProfile {
                zone_lengths,
                touched_zones,
                owner_zone,
            },
        );
    }
    profiles
}

fn distance3(left: [f64; 3], right: [f64; 3]) -> f64 {
    let dx = right[0] - left[0];
    let dy = right[1] - left[1];
    let dz = right[2] - left[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}
