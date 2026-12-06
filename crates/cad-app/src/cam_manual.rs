//! Explicit CAM path choices, separate from CAD geometry and automatic planning.
use std::collections::BTreeSet;

use bevy::prelude::*;
use bevy_egui::egui;

use crate::{
    cam::UnitId,
    cam_analysis::{CamAnalysis, UnitDirection},
    SelectionState, ViewerState,
};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Choice {
    pub direction: Option<UnitDirection>,
    pub start: Option<[f64; 3]>,
}

pub fn reverse(direction: UnitDirection) -> UnitDirection {
    match direction {
        UnitDirection::Forward => UnitDirection::Reverse,
        UnitDirection::Reverse => UnitDirection::Forward,
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f64>()
        .sqrt()
}

pub fn on_segment(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> [f64; 3] {
    let d: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let len = d.iter().map(|v| v * v).sum::<f64>();
    let t = if len > 1e-20 {
        ((0..3).map(|i| (p[i] - a[i]) * d[i]).sum::<f64>() / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    std::array::from_fn(|i| a[i] + d[i] * t)
}

pub fn nearest(path: &[[f64; 3]], p: [f64; 3], closed: bool) -> Option<[f64; 3]> {
    if !closed {
        return [*path.first()?, *path.last()?]
            .into_iter()
            .min_by(|a, b| distance(*a, p).total_cmp(&distance(*b, p)));
    }
    (0..path.len())
        .map(|i| on_segment(path[i], path[(i + 1) % path.len()], p))
        .min_by(|a, b| distance(*a, p).total_cmp(&distance(*b, p)))
}

pub fn entry(
    choice: &Choice,
    path: &[[f64; 3]],
    closed: bool,
    automatic: (UnitDirection, [f64; 3], [f64; 3]),
) -> Option<(UnitDirection, [f64; 3], [f64; 3])> {
    let mut direction = choice.direction.unwrap_or(automatic.0);
    if closed {
        let start = nearest(path, choice.start.unwrap_or(automatic.1), true)?;
        return Some((direction, start, start));
    }
    let (a, b) = (*path.first()?, *path.last()?);
    if let Some(p) = choice.start {
        direction = if distance(a, p) <= distance(b, p) {
            UnitDirection::Forward
        } else {
            UnitDirection::Reverse
        };
    }
    Some(if direction == UnitDirection::Forward {
        (direction, a, b)
    } else {
        (direction, b, a)
    })
}

pub fn reverse_units(state: &mut ViewerState, units: &BTreeSet<UnitId>) {
    if !crate::licensing::require(state) || !state.derived.sources_current() {
        return;
    }
    let before = crate::cam_parameters::snapshot(state);
    for unit in state
        .analysis
        .plan
        .groups
        .iter()
        .flat_map(|g| &g.units)
        .filter(|u| units.contains(&u.unit_id))
    {
        let choice = state
            .analysis
            .path_overrides
            .entry(unit.unit_id)
            .or_default();
        choice.direction = Some(reverse(unit.direction));
        if state.cam.unit(unit.unit_id).is_some_and(|u| !u.closed) && choice.start.is_some() {
            choice.start = Some(unit.end_point);
        }
    }
    state.analysis.rebuild_plan(&state.machining, &state.cam);
    crate::cam_parameters::commit(state, before, "反转所选加工方向");
}

#[derive(Clone, Copy)]
pub enum Reset {
    Direction,
    Start,
    Order,
    Boundary,
    Z,
    All,
}

impl Reset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Direction => "加工方向",
            Self::Start => "加工起点",
            Self::Order => "加工顺序",
            Self::Boundary => "端面安排",
            Self::Z => "Z 修正覆盖",
            Self::All => "全部人工设置",
        }
    }
    fn apply(
        self,
        setup: &mut crate::cam_analysis::MachiningSetup,
        targets: Option<&BTreeSet<UnitId>>,
    ) {
        let selected = |id: &UnitId| targets.is_none_or(|ids| ids.contains(id));
        if matches!(self, Self::Direction | Self::Start | Self::All) {
            for (id, choice) in &mut setup.path_overrides {
                if selected(id) {
                    if matches!(self, Self::Direction | Self::All) {
                        choice.direction = None;
                    }
                    if matches!(self, Self::Start | Self::All) {
                        choice.start = None;
                    }
                }
            }
            setup
                .path_overrides
                .retain(|_, c| c.direction.is_some() || c.start.is_some());
        }
        if matches!(self, Self::Order | Self::All) {
            setup.execution_order.retain(|id| !selected(id));
            if setup.execution_order.len() < 2 {
                setup.execution_order.clear();
            }
            // Legacy group orders reset as a whole.
            setup.orders.retain(|order| {
                !targets.is_none_or(|ids| order.units.iter().any(|id| ids.contains(id)))
            });
        }
        if matches!(self, Self::Z | Self::All) {
            setup.z_overrides.retain(|id, _| !selected(id));
        }
        if matches!(self, Self::Boundary | Self::All) {
            let mut members = targets.cloned().unwrap_or_default();
            let affected: BTreeSet<_> = setup
                .logical_faces
                .iter()
                .filter(|(_, face)| targets.is_none_or(|ids| !face.members.is_disjoint(ids)))
                .map(|(id, face)| {
                    members.extend(&face.members);
                    *id
                })
                .collect();
            let selected = |id: &UnitId| targets.is_none() || members.contains(id);
            setup.logical_faces.retain(|id, _| !affected.contains(id));
            setup.sections.retain(|id, _| !selected(id));
            setup.pairs.retain(|(a, b)| !selected(a) && !selected(b));
            setup.trims.retain(|id| !selected(id));
            setup.orders.retain(|o| {
                !o.left.is_some_and(|id| selected(&id)) && !o.right.is_some_and(|id| selected(&id))
            });
        }
        if matches!(self, Self::All) && targets.is_none() {
            setup.pending.clear();
        }
    }
}

pub fn reset(state: &mut ViewerState, kind: Reset, targets: Option<BTreeSet<UnitId>>) {
    if !crate::licensing::require(state) || !state.derived.sources_current() {
        return;
    }
    let before = crate::cam_parameters::snapshot(state);
    let mut setup = state.analysis.setup();
    kind.apply(&mut setup, targets.as_ref());
    match CamAnalysis::restore_history(setup, &state.machining, &state.cam) {
        Ok(analysis) => {
            state.analysis = analysis;
            if matches!(kind, Reset::Boundary | Reset::All) {
                state.manual_pair = [None, None];
            }
            crate::cam_parameters::commit(state, before, format!("恢复自动：{}", kind.label()));
        }
        Err(error) => crate::push_message(state, error),
    }
}

pub fn menu(
    ui: &mut egui::Ui,
    state: &ViewerState,
    targets: Option<&BTreeSet<UnitId>>,
) -> Option<Reset> {
    let mut command = None;
    ui.menu_button(
        if targets.is_some() {
            "取消所选人工设置"
        } else {
            "取消人工设置"
        },
        |ui| {
            ui.weak(if targets.is_some() {
                "作用于所选；排序恢复所选单元的自动位置"
            } else {
                "作用于全部加工单元"
            });
            for kind in [
                Reset::Direction,
                Reset::Start,
                Reset::Order,
                Reset::Boundary,
                Reset::Z,
                Reset::All,
            ] {
                let mut setup = state.analysis.setup();
                let before = setup.clone();
                kind.apply(&mut setup, targets);
                if ui
                    .add_enabled(setup != before, egui::Button::new(kind.label()))
                    .clicked()
                {
                    command = Some(kind);
                    ui.close();
                }
            }
            ui.weak("恢复自动策略；保留 CAD、管材截面及全局工艺配置。可撤销。");
        },
    );
    command
}

/// Use the current Bevy release event: egui's multipass input snapshot is from the previous UI pass in Update.
pub fn click(state: &mut ViewerState, unit: UnitId, cursor: Vec2) {
    let now = std::time::Instant::now();
    let double = state
        .cam_workspace
        .last_manual_click
        .take()
        .is_some_and(|(id, p, time)| {
            id == unit && cursor.distance(p) <= 6.0 && now.duration_since(time).as_millis() <= 400
        });
    if double {
        reverse_units(state, &[unit].into_iter().collect());
    } else {
        state.cam_workspace.last_manual_click = Some((unit, cursor, now));
    }
}

pub struct Drag {
    pub unit: UnitId,
    pub point: Option<([f64; 3], [f64; 3])>,
    samples: Vec<([f64; 3], [f64; 3])>,
    closed: bool,
    origin: Vec2,
    epoch: (u64, crate::cam_sync::Inputs),
}

/// Own an arrow gesture before ordinary canvas selection; one release is one history item.
pub fn pointer(
    state: &mut ViewerState,
    selection: &mut SelectionState,
    keys: &ButtonInput<KeyCode>,
    camera: &Camera,
    transform: &GlobalTransform,
    cursor: Vec2,
    mouse: &ButtonInput<MouseButton>,
    enabled: bool,
) -> bool {
    if !enabled
        || keys.just_pressed(KeyCode::Escape)
        || state
            .cam_workspace
            .manual_drag
            .as_ref()
            .is_some_and(|d| d.epoch != (state.load_version, state.derived.inputs))
    {
        if state.cam_workspace.manual_drag.take().is_some() {
            selection.drag_start = None;
            selection.drag_current = None;
            return true;
        }
        return false;
    }
    let canvas = state.cam_workspace.ui.canvas.unwrap_or(egui::Rect::NOTHING);
    let on_canvas = canvas.contains(egui::pos2(cursor.x, cursor.y));
    if state.cam_workspace.manual_drag.is_none()
        && on_canvas
        && state.derived.trajectory_current()
        && mouse.just_pressed(MouseButton::Left)
        && ![
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::ShiftLeft,
            KeyCode::ShiftRight,
            KeyCode::AltLeft,
            KeyCode::AltRight,
        ]
        .iter()
        .any(|key| keys.pressed(*key))
    {
        if let Some(unit) = state
            .cam_workspace
            .arrow_hit(state.view, camera, transform, cursor, canvas, &state.cam)
        {
            if let Some(plan) = state
                .analysis
                .plan
                .groups
                .iter()
                .flat_map(|g| &g.units)
                .find(|u| u.unit_id == unit)
            {
                if let Some(samples) = crate::cam_trajectory::entry_candidates(
                    plan,
                    &state.machining,
                    &state.cam,
                    &state.analysis,
                    state.gcode_profile.rotary_config(),
                ) {
                    state.cam_workspace.manual_drag = Some(Drag {
                        unit,
                        point: None,
                        samples,
                        closed: state.cam.unit(unit).is_some_and(|u| u.closed),
                        origin: cursor,
                        epoch: (state.load_version, state.derived.inputs),
                    });
                    selection.cam_selected = [unit].into_iter().collect();
                }
            }
        }
    }
    let Some(mut drag) = state.cam_workspace.manual_drag.take() else {
        return false;
    };
    selection.drag_start = None;
    selection.drag_current = None;
    if on_canvas {
        let project = |p| state.view.project(camera, transform, p);
        let mut best: Option<(f32, ([f64; 3], [f64; 3]))> = None;
        let mut offer = |point: ([f64; 3], [f64; 3]), distance: f32| {
            if best.as_ref().is_none_or(|(d, _)| distance < *d) {
                best = Some((distance, point));
            }
        };
        if drag.closed {
            for pair in drag.samples.windows(2) {
                let (Some(a), Some(b)) = (project(pair[0].1), project(pair[1].1)) else {
                    continue;
                };
                let d = b - a;
                let t = if d.length_squared() > 1e-6 {
                    ((cursor - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                offer(
                    (
                        std::array::from_fn(|i| {
                            pair[0].0[i] + (pair[1].0[i] - pair[0].0[i]) * t as f64
                        }),
                        std::array::from_fn(|i| {
                            pair[0].1[i] + (pair[1].1[i] - pair[0].1[i]) * t as f64
                        }),
                    ),
                    (cursor - a - d * t).length_squared(),
                );
            }
        } else {
            for point in drag.samples.first().into_iter().chain(drag.samples.last()) {
                if let Some(p) = project(point.1) {
                    offer(*point, (cursor - p).length_squared());
                }
            }
        }
        drag.point = best.map(|(_, p)| p);
    } else {
        drag.point = None;
    }
    if mouse.just_released(MouseButton::Left) {
        if cursor.distance(drag.origin) < 4.0 {
            click(state, drag.unit, cursor);
        } else if let Some((point, _)) = drag.point {
            state.cam_workspace.last_manual_click = None;
            let before = crate::cam_parameters::snapshot(state);
            let choice = state.analysis.path_overrides.entry(drag.unit).or_default();
            choice.start = Some(point);
            if !drag.closed {
                choice.direction = Some(if distance(point, drag.samples[0].0) < 1e-8 {
                    UnitDirection::Forward
                } else {
                    UnitDirection::Reverse
                });
            }
            state.analysis.rebuild_plan(&state.machining, &state.cam);
            crate::cam_parameters::commit(state, before, "设置人工加工起点");
        }
    } else if mouse.pressed(MouseButton::Left) {
        state.cam_workspace.manual_drag = Some(drag);
    }
    true
}
