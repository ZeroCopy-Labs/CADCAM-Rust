//! CAM visibility and selectable corrected geometry; never changes machining inputs.
use std::{collections::BTreeMap, path::PathBuf};

use bevy::prelude::*;
use bevy_egui::egui;
use serde::{Deserialize, Serialize};

use crate::{
    cad_pick::PickCache,
    cam::UnitId,
    cam_sync::Inputs,
    display::{DisplayData, DisplayPath},
    ViewerState,
};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub original: bool,
    pub units: bool,
    pub paths: bool,
    pub cutting: bool,
    pub rapid: bool,
    pub fly: bool,
    pub arrows: bool,
    pub unit_numbers: bool,
    pub section_numbers: bool,
    pub section_aids: bool,
    pub safe_height: bool,
    pub toolhead: bool,
    pub tool_direction: bool,
    pub axes: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            original: true,
            units: true,
            paths: true,
            cutting: true,
            rapid: true,
            fly: true,
            arrows: true,
            unit_numbers: true,
            section_numbers: true,
            section_aids: false,
            safe_height: false,
            toolhead: true,
            tool_direction: true,
            axes: true,
        }
    }
}

impl DisplaySettings {
    fn path() -> PathBuf {
        super::gcode_config_path().with_file_name("cam-workspace.toml")
    }

    pub fn load() -> Result<Self, String> {
        match std::fs::read_to_string(Self::path()) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("CAM 显示偏好读取失败：{e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("CAM 显示偏好读取失败：{e}")),
        }
    }

    pub fn menu(&mut self, ui: &mut egui::Ui, open: &mut bool) -> Result<(), String> {
        let before = *self;
        *open = ui
            .menu_button("CAM 显示", |ui| {
                ui.checkbox(&mut self.original, "原图元");
                ui.checkbox(&mut self.units, "加工单元（修正后）");
                ui.checkbox(&mut self.paths, "加工路径");
                ui.indent("cam_path_layers", |ui| {
                    ui.checkbox(&mut self.cutting, "切削");
                    ui.checkbox(&mut self.rapid, "普通空移");
                    ui.checkbox(&mut self.fly, "飞扫关光连接");
                });
                ui.separator();
                ui.checkbox(&mut self.arrows, "加工箭头");
                ui.checkbox(&mut self.unit_numbers, "加工编号");
                ui.checkbox(&mut self.section_numbers, "截面编号");
                ui.checkbox(&mut self.section_aids, "区位与截面辅助");
                ui.checkbox(&mut self.safe_height, "安全高度辅助")
                    .on_hover_text("当前 A 姿态下的机床旋转安全 Z 参考框，不代表碰撞检查结果");
                ui.checkbox(&mut self.toolhead, "刀头位置");
                ui.checkbox(&mut self.tool_direction, "刀头方向");
                ui.checkbox(&mut self.axes, "坐标辅助");
                ui.separator();
                ui.small("点选/框选原图或修正后单元；双击单元反向，拖动红箭头设置起点。");
                ui.small("仅当前单元、仅已播放只过滤加工路径，不隐藏加工单元。");
                if ui.button("恢复默认显示").clicked() {
                    *self = Self::default();
                }
            })
            .inner
            .is_some();
        if *self != before {
            let path = Self::path();
            let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(path.parent().unwrap())
                .and_then(|_| std::fs::write(&path, text))
                .map_err(|e| format!("CAM 显示偏好保存失败（{}）：{e}", path.display()))?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Workspace {
    pub manual_drag: Option<crate::cam_manual::Drag>,
    pub last_manual_click: Option<(UnitId,Vec2,std::time::Instant)>,
    pub display: DisplaySettings,
    pub ui: crate::cam_ui::Controls,
    pub menu_open: bool,
    corrected: DisplayData,
    pub picking: PickCache,
    centers: BTreeMap<UnitId, [f64; 3]>,
    pub scene_bounds: Option<([f64; 3], [f64; 3])>,
    // The first member ID represents a whole corrected unit in the existing pick cache.
    geometry_key: Option<(u64, Inputs, bool)>,
    reorder_outline: Option<(u64, Inputs)>,
    pick_key: Option<(u64, Inputs, bool, bool, bool, bool)>,
    pick_revision: u64,
    pick_data: DisplayData,
}

/// All consumers use this snapshot: render, labels and point/window/crossing picks.
pub fn prepare(state: &mut ViewerState) {
    let valid = state.derived.trajectory_current()
        && state.trajectory.as_ref().is_some_and(|t| t.error.is_none());
    let version = valid.then_some(state.derived.inputs);
    state
        .trajectory_view
        .prepare(state.trajectory.as_ref(), state.program.as_deref(), version);
    let key = (state.load_version, state.derived.inputs, valid);
    let workspace = &mut state.cam_workspace;
    let keep_outline = state.derived.sources_current()
        && state.trajectory.is_none()
        && workspace.reorder_outline == Some((key.0, key.1));
    if !keep_outline {
        workspace.reorder_outline = None;
    }
    if !keep_outline && workspace.geometry_key != Some(key) {
        workspace.geometry_key = Some(key);
        workspace.corrected.paths.clear();
        workspace.centers.clear();
        let center = state
            .analysis
            .tube_section
            .as_ref()
            .map(|s| [s.center_y, s.center_z]);
        workspace.scene_bounds = state
            .trajectory_view
            .scene_bounds(state.program.as_deref(), center);
        let units: BTreeMap<_, _> = state
            .analysis
            .plan
            .groups
            .iter()
            .flat_map(|g| &g.units)
            .filter_map(|u| {
                state
                    .cam
                    .unit(u.unit_id)?
                    .members
                    .first()
                    .map(|id| (u.order, (u.unit_id, *id)))
            })
            .collect();
        let mut bounds: BTreeMap<UnitId, ([f64; 3], [f64; 3])> = BTreeMap::new();
        let mut previous_cut = false;
        let mut previous_range = None;
        for segment in state.trajectory_view.segments() {
            let owner = segment.order.and_then(|order| units.get(&order));
            let Some(&(unit, entity_id)) = owner.filter(|_| segment.cutting) else {
                previous_cut = false;
                continue;
            };
            let a = crate::cam_view::workpiece(segment.a, segment.angles[0], center);
            let b = crate::cam_view::workpiece(segment.b, segment.angles[1], center);
            if !a.iter().chain(&b).all(|v| v.is_finite()) {
                previous_cut = false;
                continue;
            }
            let bound = bounds
                .entry(unit)
                .or_insert(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]));
            for p in [a, b] {
                for i in 0..3 {
                    bound.0[i] = bound.0[i].min(p[i]);
                    bound.1[i] = bound.1[i].max(p[i]);
                }
            }
            if let Some(path) = workspace.corrected.paths.last_mut().filter(|p| {
                previous_cut
                    && previous_range == Some(segment.range)
                    && p.entity_id == entity_id
                    && p.points.last() == Some(&a)
            }) {
                path.points.push(b);
            } else {
                workspace.corrected.paths.push(DisplayPath {
                    entity_id,
                    visible: true,
                    color: [0.2, 0.85, 0.75],
                    points: vec![a, b],
                });
            }
            previous_cut = true;
            previous_range = Some(segment.range);
        }
        workspace.centers = bounds
            .into_iter()
            .map(|(id, (min, max))| (id, std::array::from_fn(|i| (min[i] + max[i]) * 0.5)))
            .collect();
    }
    let sources = state.derived.sources_current();
    let pick_key = (
        key.0,
        key.1,
        key.2,
        sources,
        workspace.display.original,
        workspace.display.units,
    );
    if workspace.pick_key != Some(pick_key) {
        workspace.pick_key = Some(pick_key);
        workspace.pick_revision += 1;
        workspace.pick_data.paths.clear();
        if sources && workspace.display.original {
            let text_ids: std::collections::BTreeSet<_> = state
                .display
                .entities
                .iter()
                .filter(|e| e.kind == "TEXT")
                .map(|e| e.id)
                .collect();
            workspace.pick_data.paths.extend(
                state
                    .display
                    .paths
                    .iter()
                    .filter(|p| {
                        p.visible
                            && !text_ids.contains(&p.entity_id)
                            && state.cam.unit_for_entity(p.entity_id).is_some()
                    })
                    .cloned(),
            );
        }
        if workspace.display.units {
            workspace
                .pick_data
                .paths
                .extend(workspace.corrected.paths.iter().cloned());
        }
    }
}

pub fn update_picking(state: &mut ViewerState, camera: &Camera, transform: &GlobalTransform) {
    prepare(state);
    let workspace = &mut state.cam_workspace;
    workspace.picking.update(
        &workspace.pick_data,
        state.view,
        camera,
        transform,
        state.load_version,
        (workspace.pick_revision, 0),
    );
}

impl Workspace {
    pub fn keep_units_during_reorder(&mut self, load: u64, inputs: Inputs) {
        // Retain only the last visible outlines during a plan-only rebuild. Their IDs are stable.
        self.reorder_outline = Some((load, inputs));
    }

    pub fn arrow_hit(&self, frame:crate::cad_view::ViewFrame, camera:&Camera, transform:&GlobalTransform,
        cursor:Vec2, canvas:egui::Rect, cam:&crate::cam::CamModel) -> Option<UnitId> {
        if self.reorder_outline.is_some() {
            return None;
        }
        if !self.display.arrows { return None; }
        self.corrected.paths.iter().filter_map(|path| {
            let arrow = arrow_marker(path, frame, camera, transform, canvas)?;
            let p = egui::pos2(cursor.x, cursor.y);
            let distance = match arrow.tip {
                Some(tip) => {
                    let d = tip - arrow.start;
                    let t = ((p - arrow.start).dot(d) / d.length_sq()).clamp(0.0, 1.0);
                    (p - arrow.start - d * t).length_sq()
                }
                None => (p - arrow.start).length_sq(),
            };
            (distance<=100.0).then_some((distance,cam.unit_for_entity(path.entity_id)?))
        }).min_by(|a,b|a.0.total_cmp(&b.0)).map(|(_,id)|id)
    }

    pub fn selection_bounds(
        &self,
        cam: &crate::cam::CamModel,
        selected: &std::collections::BTreeSet<UnitId>,
    ) -> Option<([f64; 3], [f64; 3])> {
        if !self.display.units {
            return None;
        }
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for path in self.corrected.paths.iter().filter(|p| {
            cam.unit_for_entity(p.entity_id)
                .is_some_and(|id| selected.contains(&id))
        }) {
            for p in &path.points {
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
        }
        min[0].is_finite().then_some((min, max))
    }

    pub fn draw_units(
        &self,
        gizmos: &mut Gizmos,
        selected_gizmos: &mut Gizmos<super::SelectedGizmos>,
        frame: crate::cad_view::ViewFrame,
        cam: &crate::cam::CamModel,
        selected: &std::collections::BTreeSet<UnitId>,
        hovered: Option<UnitId>,
    ) {
        if !self.display.units {
            return;
        }
        for path in &self.corrected.paths {
            let unit = cam.unit_for_entity(path.entity_id);
            let selected = unit.is_some_and(|id| selected.contains(&id));
            let hovered = unit.is_some() && unit == hovered;
            let color = if selected {
                Color::srgb(1.0, 0.82, 0.22)
            } else if hovered {
                super::CAD_HOVER_COLOR
            } else {
                Color::srgb(0.2, 0.85, 0.75)
            };
            for pair in path.points.windows(2) {
                let a = frame.point(pair[0]);
                let b = frame.point(pair[1]);
                if a.is_finite() && b.is_finite() {
                    if selected || hovered {
                        selected_gizmos.line(a, b, color);
                    } else {
                        gizmos.line(a, b, color);
                    }
                }
            }
        }
    }

    pub fn draw_labels(
        &self,
        context: &egui::Context,
        frame: crate::cad_view::ViewFrame,
        camera: &Camera,
        transform: &GlobalTransform,
        canvas: egui::Rect,
        analysis: &crate::cam_analysis::CamAnalysis,
        cam: &crate::cam::CamModel,
        source: &DisplayData,
    ) {
        let painter = context
            .layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("cam_unit_annotations"),
            ))
            .with_clip_rect(canvas);
        let screen = |p| {
            frame
                .project(camera, transform, p)
                .map(|p| egui::pos2(p.x, p.y))
                .filter(|p| canvas.contains(*p))
        };
        if self.display.arrows && self.reorder_outline.is_none() {
            for path in &self.corrected.paths {
                if let Some(arrow) = arrow_marker(path, frame, camera, transform, canvas) {
                    let red = egui::Color32::from_rgb(255,64,64);
                    painter.circle_filled(arrow.start, 4.5, red);
                    let Some(tip) = arrow.tip else { continue; };
                    let direction = (tip - arrow.start).normalized();
                    let perpendicular = egui::vec2(-direction.y, direction.x);
                    let stroke = egui::Stroke::new(3.0, red);
                    painter.line_segment([arrow.start, tip], stroke);
                    for side in [-1.0, 1.0] {
                        painter.line_segment(
                            [tip, tip - direction * 10.5 + perpendicular * (6.75 * side)],
                            stroke,
                        );
                    }
                }
            }
        }
        if self.manual_drag.is_some() {
            context.set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if self.display.arrows && context.pointer_latest_pos().is_some_and(|p|
            canvas.contains(p) && self.arrow_hit(frame,camera,transform,Vec2::new(p.x,p.y),canvas,cam).is_some()) {
            context.set_cursor_icon(egui::CursorIcon::Grab);
        }
        if let Some(drag) = &self.manual_drag {
            if let Some((_,point)) = drag.point {
                if let Some(p) = screen(point) {
                    painter.circle_stroke(p,8.0,egui::Stroke::new(2.0,egui::Color32::YELLOW));
                    label(&painter,p+egui::vec2(14.0,-14.0),"松开设置起点 · Esc 取消",egui::Color32::YELLOW);
                }
            }
        }
        if !self.display.unit_numbers && !self.display.section_numbers {
            return;
        }
        let orders: BTreeMap<_, _> = analysis
            .plan
            .groups
            .iter()
            .flat_map(|g| &g.units)
            .filter(|_| self.display.unit_numbers && self.display.section_numbers)
            .map(|u| (u.unit_id, u.order))
            .collect();
        if self.display.unit_numbers {
            for unit in analysis.plan.groups.iter().flat_map(|g| &g.units) {
                if self.display.section_numbers && unit.machining_cut {
                    continue;
                }
                let center = self
                    .centers
                    .get(&unit.unit_id)
                    .copied()
                    .or_else(|| super::unit_center(source, cam, unit.unit_id));
                if let Some(p) = center.and_then(screen) {
                    let color = if unit.machining_cut {
                        egui::Color32::from_rgb(255, 214, 80)
                    } else {
                        egui::Color32::from_rgb(64, 146, 255)
                    };
                    painter.circle_filled(p, if unit.machining_cut { 3.0 } else { 2.5 }, color);
                    label(
                        &painter,
                        p + egui::vec2(7.0, 0.0),
                        &unit.order.to_string(),
                        egui::Color32::WHITE,
                    );
                }
            }
        }
        if self.display.section_numbers {
            for (i, section) in analysis.machining_sections.iter().enumerate() {
                for member in &section.boundary_units {
                let center = self
                    .centers
                    .get(member)
                    .copied()
                    .or_else(|| super::unit_center(source, cam, *member));
                if let Some(p) = center.and_then(screen) {
                    painter.circle_filled(p, 3.0, egui::Color32::from_rgb(255, 214, 80));
                    let number = i + 1;
                    let tag = match analysis.end_cut_side(section.unit_id) {
                        crate::cam_analysis::EndCutSide::Left => format!("#<{number}"),
                        crate::cam_analysis::EndCutSide::Right => format!("#{number}>"),
                        crate::cam_analysis::EndCutSide::Section => format!("#{number}"),
                    };
                    let order = self
                        .display
                        .unit_numbers
                        .then(|| orders.get(member))
                        .flatten();
                    let tag_width = painter
                        .layout_no_wrap(
                            tag.clone(),
                            egui::FontId::monospace(12.0),
                            egui::Color32::WHITE,
                        )
                        .size()
                        .x;
                    label(
                        &painter,
                        p - egui::vec2(7.0 + tag_width, 0.0),
                        &tag,
                        egui::Color32::WHITE,
                    );
                    if let Some(order) = order {
                        label(
                            &painter,
                            p + egui::vec2(7.0, 0.0),
                            &order.to_string(),
                            egui::Color32::WHITE,
                        );
                    }
                }
            }
            }
        }
    }

    pub fn draw_section_aids(
        &self,
        gizmos: &mut Gizmos,
        frame: crate::cad_view::ViewFrame,
        analysis: &crate::cam_analysis::CamAnalysis,
        source: &DisplayData,
    ) {
        if !self.display.section_aids {
            return;
        }
        let (Some(section), Some(bounds)) = (analysis.tube_section.as_ref(), source.bounds) else {
            return;
        };
        let hy = section.half_y();
        let hz = section.half_z();
        let r = section.corner_radius();
        // Rounded cross sections and the eight straight/corner seams identify the face zones.
        let mut outline = Vec::new();
        for (cy, cz, start) in [
            (hy - r, hz - r, 0.0_f64),
            (-hy + r, hz - r, 90.0),
            (-hy + r, -hz + r, 180.0),
            (hy - r, -hz + r, 270.0),
        ] {
            for step in 0..=12 {
                let angle = (start + step as f64 * 7.5).to_radians();
                outline.push([
                    section.center_y + cy + r * angle.cos(),
                    section.center_z + cz + r * angle.sin(),
                ]);
            }
        }
        outline.push(outline[0]);
        let color = Color::srgb(0.24, 0.38, 0.47);
        for x in [bounds.min_x, bounds.max_x] {
            for pair in outline.windows(2) {
                gizmos.line(
                    frame.point([x, pair[0][0], pair[0][1]]),
                    frame.point([x, pair[1][0], pair[1][1]]),
                    color,
                );
            }
        }
        for i in [0, 12, 13, 25, 26, 38, 39, 51] {
            let [y, z] = outline[i];
            gizmos.line(
                frame.point([bounds.min_x, y, z]),
                frame.point([bounds.max_x, y, z]),
                color,
            );
        }
    }
}

fn label(painter: &egui::Painter, p: egui::Pos2, text: &str, color: egui::Color32) {
    let galley = painter.layout_no_wrap(text.into(), egui::FontId::monospace(12.0), color);
    let p = p - egui::vec2(0.0, galley.size().y * 0.5);
    let rect = egui::Rect::from_min_size(
        p - egui::vec2(3.0, 2.0),
        galley.size() + egui::vec2(6.0, 4.0),
    );
    painter.rect_filled(
        rect,
        3.0,
        egui::Color32::from_rgba_unmultiplied(8, 12, 18, 210),
    );
    painter.galley(p, galley, color);
}

fn arrow_marker(path:&DisplayPath, frame:crate::cad_view::ViewFrame, camera:&Camera,
    transform:&GlobalTransform,canvas:egui::Rect) -> Option<ArrowMarker> {
    let start_point = *path.points.first()?;
    let screen = |p: [f64; 3]| frame.project(camera, transform, p).map(|p| egui::pos2(p.x, p.y));
    let start = screen(start_point)?;
    if !canvas.contains(start) { return None; }
    // A screen-distance threshold made the arrow jump between samples while
    // zooming or orbiting. Use the first non-zero 3D tangent instead: its
    // projected direction is continuous and independent of zoom.
    let tip = arrow_tangent(&path.points).and_then(|tangent| {
        let step = frame.pixel_size.max(1e-12) * 20.0;
        let ahead = std::array::from_fn(|i| start_point[i] + tangent[i] * step);
        let ahead = screen(ahead)?;
        let direction = ahead - start;
        (direction.x.is_finite() && direction.y.is_finite() && direction.length_sq() > 1.0)
            .then(|| start + direction.normalized() * 27.0)
    });
    Some(ArrowMarker { start, tip })
}

struct ArrowMarker {
    start: egui::Pos2,
    tip: Option<egui::Pos2>,
}

fn arrow_tangent(points: &[[f64; 3]]) -> Option<[f64; 3]> {
    points.windows(2).find_map(|pair| {
        let delta = [
            pair[1][0] - pair[0][0],
            pair[1][1] - pair[0][1],
            pair[1][2] - pair[0][2],
        ];
        let length = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        (length > 1e-9).then(|| [delta[0] / length, delta[1] / length, delta[2] / length])
    })
}
