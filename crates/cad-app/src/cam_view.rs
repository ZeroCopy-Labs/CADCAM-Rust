//! Read-only machine-coordinate trajectory inspection, separate from CAD workpiece coordinates.

use crate::{
    cam::UnitId,
    cam_analysis::CamAnalysis,
    cam_sync::Inputs,
    cam_trajectory::{ArcPlane, MachineMoveKind, MachinePose, MachineTrajectory},
};
use bevy_egui::egui;
use bevy::prelude::*;
use std::time::Instant;

pub(crate) struct Segment {
    pub a: [f64; 3],
    pub b: [f64; 3],
    // Semantic motion index in the unit cache; physical line index in the output cache.
    movement: usize,
    pub cutting: bool,
    fly: bool,
    pub angles: [f64; 2],
    pub order: Option<u32>,
    pub range: usize,
}

pub struct TrajectoryView {
    pub open: bool,
    projection: usize,
    only_unit: bool,
    show_cutting: bool,
    show_rapid: bool,
    zoom: f64,
    pan: egui::Vec2,
    version: Option<Inputs>,
    segments: Vec<Segment>,
    output_segments: Vec<Segment>,
    timeline: crate::cam_timeline::Timeline,
    selection_changed: bool,
    played_only: bool,
    playing: bool,
    rate: f64,
    tick: Instant,
    fraction: f64,
    code_cursor: Option<CodeCursor>,
}

struct CodeCursor {
    line: usize,
    range: Option<crate::cam_trajectory::TrajectoryUnitRange>,
    position: Option<crate::gcode_program::EmittedMove>,
}

impl Default for TrajectoryView {
    fn default() -> Self {
        Self {
            open: false,
            projection: 3,
            only_unit: false,
            show_cutting: true,
            show_rapid: true,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            version: None,
            segments: Vec::new(),
            output_segments: Vec::new(),
            timeline: Default::default(),
            selection_changed: false,
            played_only: false,
            playing: false,
            rate: 120.0,
            tick: Instant::now(),
            fraction: 0.0,
            code_cursor: None,
        }
    }
}

impl TrajectoryView {
    pub(crate) fn prepare(
        &mut self,
        trajectory: Option<&MachineTrajectory>,
        program: Option<&crate::gcode_program::Program>,
        version: Option<Inputs>,
    ) {
        let ready = trajectory.is_some_and(|t| t.error.is_none() && !t.moves.is_empty())
            && program.is_some_and(|p| !p.lines.is_empty())
            && version.is_some();
        if !ready {
            self.version = None;
            self.segments.clear();
            self.output_segments.clear();
            self.playing = false;
            self.code_cursor = None;
            self.timeline = Default::default();
            self.selection_changed = false;
            return;
        }
        if self.version != version {
            self.segments = plot_segments(trajectory.unwrap());
            self.output_segments = plot_output(program.unwrap());
            self.version = version;
            self.code_cursor = None;
            self.set_line(0, program.unwrap());
            self.selection_changed = false;
            self.playing = false;
            self.fraction = 0.0;
            self.timeline = Default::default();
            self.zoom = 1.0;
            self.pan = egui::Vec2::ZERO;
        }
    }

    pub(crate) fn segments(&self) -> &[Segment] {
        &self.segments
    }

    pub(crate) fn code_line(&self) -> Option<usize> {
        self.code_cursor.as_ref().map(|c| c.line)
    }

    pub(crate) fn current_unit(&self) -> Option<UnitId> {
        self.current_range().map(|r| r.unit_id)
    }

    pub(crate) fn focus_code_line(
        &mut self,
        index: usize,
        program: &crate::gcode_program::Program,
    ) {
        self.playing = false;
        self.fraction = 0.0;
        self.set_line(index, program);
        self.selection_changed = true;
    }

    pub(crate) fn pause(&mut self) {
        self.playing = false;
    }

    fn set_line(&mut self, index: usize, program: &crate::gcode_program::Program) {
        let Some(line) = program.lines.get(index) else {
            return;
        };
        if self.code_line() == Some(index) {
            return;
        }
        self.code_cursor = Some(CodeCursor {
            line: index,
            range: line.origin.range.map(|i| program.ranges[i]),
            position: line.position.map(|i| program.steps[i]),
        });
        self.selection_changed = true;
    }

    pub(crate) fn take_selection(&mut self) -> Option<Option<UnitId>> {
        std::mem::take(&mut self.selection_changed).then(|| self.current_unit())
    }

    fn current_pose(&self) -> Option<MachinePose> {
        self.code_cursor
            .as_ref()
            .and_then(|c| c.position.map(|p| p.to))
    }

    fn current_range(&self) -> Option<crate::cam_trajectory::TrajectoryUnitRange> {
        self.code_cursor.as_ref().and_then(|c| c.range)
    }

    fn visible(
        &self,
        s: &Segment,
        order: Option<u32>,
        display: &crate::cam_workspace::DisplaySettings,
    ) -> bool {
        display.paths
            && (if s.cutting {
                display.cutting
            } else if s.fly {
                display.fly
            } else {
                display.rapid
            })
            && (!self.only_unit || s.order == order)
            && (!self.played_only || s.movement <= self.code_line().unwrap_or(0))
    }

    pub fn overlay_bounds(
        &self,
        trajectory: Option<&MachineTrajectory>,
        display: &crate::cam_workspace::DisplaySettings,
        center: Option<[f64; 2]>,
    ) -> Option<([f64; 3], [f64; 3])> {
        trajectory.filter(|_| self.version.is_some())?;
        let order = self.current_range().map(|r| r.order);
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for s in &self.output_segments {
            if !self.visible(s, order, display) {
                continue;
            }
            for p in [
                workpiece(s.a, s.angles[0], center),
                workpiece(s.b, s.angles[1], center),
            ] {
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
        }
        min[0].is_finite().then_some((min, max))
    }

    /// Returns a request to rebuild the current trajectory.
    pub fn controls(
        &mut self,
        ui: &mut egui::Ui,
        trajectory: Option<&MachineTrajectory>,
        program: Option<&crate::gcode_program::Program>,
        version: Option<Inputs>,
        enabled: bool,
    ) -> bool {
        self.prepare(trajectory, program, version);
        if !enabled {
            self.playing = false;
        }
        let mut rebuild = false;
        ui.add_enabled_ui(enabled,|ui| {
            let Some(program)=program.filter(|_| self.version.is_some()) else {
                if let Some(error)=trajectory.and_then(|t| t.error.as_ref()) {
                    ui.colored_label(egui::Color32::LIGHT_RED,error);
                } else { ui.weak("代码与刀路待生成，旧结果已隐藏。"); }
                rebuild=ui.button("重算刀路").clicked(); return;
            };
            let last=program.lines.len()-1;
            let elapsed=self.tick.elapsed().as_secs_f64().min(0.25); self.tick=Instant::now();
            if self.playing {
                self.fraction+=elapsed*self.rate;
                let count=self.fraction.floor() as usize; self.fraction-=count as f64;
                let next=self.code_line().unwrap_or(0).saturating_add(count).min(last);
                self.set_line(next,program);
                if next==last { self.playing=false; }
                ui.ctx().request_repaint();
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(if self.playing {"暂停"} else {"播放"}).clicked() {
                    if !self.playing && self.code_line()==Some(last) { self.set_line(0,program); }
                    self.playing=!self.playing; self.fraction=0.0; self.tick=Instant::now();
                }
                self.line_buttons(ui,program);
                ui.label("演示行/秒");
                ui.add(egui::DragValue::new(&mut self.rate).range(1.0..=10000.0).speed(10.0));
                ui.checkbox(&mut self.only_unit,"仅当前单元");
                ui.checkbox(&mut self.played_only,"仅已播放");
                rebuild=ui.button("重算刀路").clicked();
            });
            if let Some(line)=self.timeline.ui(ui,self.code_line().unwrap_or(0),program.lines.len()) {
                self.focus_code_line(line,program);
            }
            self.line_status(ui,program);
            ui.small("拖动粗定位；Shift + 拖动每 6 像素一行；定位条获焦后 Shift + 滚轮 / 左右键微调。播放为逐行演示，不代表实际加工时间。");
        });
        rebuild
    }

    fn line_buttons(&mut self, ui: &mut egui::Ui, program: &crate::gcode_program::Program) {
        let current = self.code_line().unwrap_or(0);
        let last = program.lines.len() - 1;
        let mut target = None;
        if ui.small_button("首行").clicked() {
            target = Some(0);
        }
        if ui.small_button("上一行").clicked() {
            target = Some(current.saturating_sub(1));
        }
        let mut line = current + 1;
        let input = ui.add(
                egui::DragValue::new(&mut line)
                    .range(1..=last + 1)
                    .speed(1)
                    .prefix("第 ")
                    .suffix(" 行"),
            );
        if input.has_focus() || input.is_pointer_button_down_on() {
            self.pause();
        }
        if input.changed() {
            target = Some(line - 1);
        }
        if ui.small_button("下一行").clicked() {
            target = Some((current + 1).min(last));
        }
        if ui.small_button("末行").clicked() {
            target = Some(last);
        }
        ui.weak(format!("/ {} 行", last + 1));
        if let Some(index) = target {
            self.focus_code_line(index, program);
        }
    }

    fn line_status(&self, ui: &mut egui::Ui, program: &crate::gcode_program::Program) {
        let index = self.code_line().unwrap_or(0);
        let line = &program.lines[index];
        let source = self.current_range().map_or_else(
            || line.origin.block.label().to_string(),
            |r| {
                format!(
                    "编号 {} · {} · {}",
                    r.order,
                    r.zone.label(),
                    r.process_label()
                )
            },
        );
        let state = line
            .motion
            .map(|i| movement_label(program.steps[i].kind))
            .unwrap_or(line.kind.label());
        ui.small(format!(
            "第 {} / {} 行 · {} · {}",
            index + 1,
            program.lines.len(),
            source,
            state
        ));
        if let Some(pose) = self.current_pose() {
            ui.monospace(format!(
                "X {:.4}  Y {:.4}  Z {:.4}  A {:.4}°",
                pose.x, pose.y, pose.z, pose.a
            ));
        } else {
            ui.colored_label(
                egui::Color32::YELLOW,
                "此行无可确定的刀头姿态；自定义运动或模态待解释。",
            );
        }
    }

    pub fn draw_overlay(
        &mut self,
        gizmos: &mut Gizmos<super::SelectedGizmos>,
        frame: super::cad_view::ViewFrame,
        trajectory: Option<&MachineTrajectory>,
        program: Option<&crate::gcode_program::Program>,
        version: Option<Inputs>,
        center: Option<[f64; 2]>,
        display: &crate::cam_workspace::DisplaySettings,
    ) {
        self.prepare(trajectory, program, version);
        let Some(t) = trajectory.filter(|_| self.version.is_some()) else {
            return;
        };
        let order = self.current_range().map(|r| r.order);
        for s in &self.output_segments {
            if !self.visible(s, order, display) {
                continue;
            }
            let color = if self.code_line() == Some(s.movement) {
                Color::srgb(1.0, 0.9, 0.1)
            } else if s.cutting {
                Color::srgb(1.0, 0.48, 0.12)
            } else if s.fly {
                Color::srgb(0.75, 0.38, 1.0)
            } else {
                Color::srgb(0.15, 0.65, 1.0)
            };
            let a = frame.point(workpiece(s.a, s.angles[0], center));
            let b = frame.point(workpiece(s.b, s.angles[1], center));
            if a.is_finite() && b.is_finite() {
                gizmos.line(a, b, color);
            }
        }
        let Some(pose) = self.current_pose() else {
            return;
        };
        let p = frame.point(workpiece(xyz(pose), pose.a, center));
        if display.toolhead && p.is_finite() {
            for direction in [Vec3::X, Vec3::Y, Vec3::Z] {
                let d = direction * (frame.pixel_size as f32 * 5.0);
                gizmos.line(p - d, p + d, Color::srgb(1.0, 0.15, 0.15));
            }
        }
        if display.tool_direction && p.is_finite() {
            let end = frame.point(workpiece(
                [pose.x, pose.y, pose.z - frame.pixel_size * 32.0],
                pose.a,
                center,
            ));
            if end.is_finite() && (end - p).length_squared() > 0.0 {
                let axis = (end - p).normalize();
                let side = axis.any_orthonormal_vector();
                let up = axis.cross(side);
                let color = Color::srgb(1.0, 0.25, 0.2);
                gizmos.line(p, end, color);
                for wing in [side, -side, up, -up] {
                    gizmos.line(
                        end,
                        end - axis * (frame.pixel_size as f32 * 7.0)
                            + wing * (frame.pixel_size as f32 * 4.0),
                        color,
                    );
                }
            }
        }
        if display.safe_height {
            let mut min = [f64::INFINITY; 2];
            let mut max = [f64::NEG_INFINITY; 2];
            for m in &t.moves {
                for (i, value) in [m.pose.x, m.pose.y].into_iter().enumerate() {
                    min[i] = min[i].min(value);
                    max[i] = max[i].max(value);
                }
            }
            let points = [
                [min[0], min[1], t.safe_z],
                [max[0], min[1], t.safe_z],
                [max[0], max[1], t.safe_z],
                [min[0], max[1], t.safe_z],
                [min[0], min[1], t.safe_z],
            ];
            for pair in points.windows(2) {
                let a = frame.point(workpiece(pair[0], pose.a, center));
                let b = frame.point(workpiece(pair[1], pose.a, center));
                if a.is_finite() && b.is_finite() {
                    gizmos.line(a, b, Color::srgb(0.4, 0.55, 0.55));
                }
            }
        }
    }
    pub fn focus_movement(
        &mut self,
        index: usize,
        program: Option<&crate::gcode_program::Program>,
    ) {
        if let Some(program) = program {
            if let Some(line) = program.movement_lines.get(index).copied().flatten() {
                self.focus_code_line(line, program);
                // Locate and phase actions preserve an existing batch selection.
                self.selection_changed = false;
            }
        }
    }

    pub fn focus_order(&mut self, order: u32, program: Option<&crate::gcode_program::Program>) {
        if let Some(program) = program {
            if let Some(range) = program.ranges.iter().find(|r| r.order == order) {
                self.focus_movement(range.start, Some(program));
            }
        }
    }

    pub fn ui(
        &mut self,
        context: &egui::Context,
        trajectory: Option<&MachineTrajectory>,
        program: Option<&crate::gcode_program::Program>,
        version: Option<Inputs>,
        display: &crate::cam_workspace::DisplaySettings,
        analysis: &CamAnalysis,
        allow_locate: bool,
    ) -> Option<UnitId> {
        if !self.open {
            return None;
        }
        self.prepare(trajectory, program, version);
        let mut open = self.open;
        let mut locate = None;
        egui::Window::new("机床轨迹查看").open(&mut open).default_size(egui::vec2(920.0, 680.0))
            .resizable(true).show(context, |ui| {
            ui.label("机床 XYZ 投影视图，A 值单独显示；不将旋转后的刀头坐标叠加到工件 CAD 坐标。");
            ui.small("蓝：空移 · 紫：飞扫关光连接 · 橙：切削 · 黄：当前段 · 红：当前点。滚轮缩放，拖动平移。");
            let Some(trajectory) = trajectory.filter(|_| version.is_some()) else {
                self.version = None;
                self.segments.clear();
                ui.label("当前轨迹尚未计算或存在待处理项，请先在 CAM / G代码配置中重算并处理提示。");
                return;
            };
            if let Some(error) = &trajectory.error { ui.colored_label(egui::Color32::LIGHT_RED, error); return; }
            if trajectory.moves.is_empty() { ui.label("没有运动段"); return; }
            ui.horizontal(|ui| {
                for (i, name) in ["XY", "XZ", "YZ", "等轴测"].into_iter().enumerate() {
                    if ui.selectable_value(&mut self.projection, i, name).changed() {
                        self.zoom = 1.0; self.pan = egui::Vec2::ZERO;
                    }
                }
                ui.checkbox(&mut self.show_cutting, "切削");
                ui.checkbox(&mut self.show_rapid, "空移");
                ui.checkbox(&mut self.only_unit, "仅当前单元（含进场）");
                if ui.button("适应轨迹").clicked() { self.zoom = 1.0; self.pan = egui::Vec2::ZERO; }
            });
            let Some(program)=program.filter(|_| self.version.is_some()) else { return; };
            ui.horizontal_wrapped(|ui| self.line_buttons(ui,program));
            self.line_status(ui,program);
            let pose=self.current_pose();
            let range=self.current_range();
            let unit = range.and_then(|r| analysis.plan.groups.iter().flat_map(|g| &g.units).find(|u| u.order == r.order));
            if let Some(range) = range { ui.small(range.process_label()); }
            ui.horizontal(|ui| {
                ui.label(unit.map(|u| format!("加工编号 {} · {} · 单元 #{:016X}", u.order, u.zone.label(), u.unit_id.0))
                    .unwrap_or_else(|| "首尾进退场 / 未关联单元".into()));
                if ui.add_enabled(unit.is_some() && allow_locate, egui::Button::new("定位对应 CAD 图元")).clicked() {
                    locate = unit.map(|u| u.unit_id);
                }
            });
            ui.small("首点仅表示首个已知姿态，不绘制未知机床位置到首点的移动；圆弧仅为显示离散，A 轴与自定义头尾指令未作机床仿真。");
            let current_line = self.code_line().unwrap_or(0);
            let visible = |s: &&Segment| (if s.cutting { self.show_cutting } else { self.show_rapid })
                && (!self.only_unit || range.is_some_and(|r| s.order == Some(r.order)))
                && (!self.played_only || s.movement <= current_line);
            let point = pose.map(|p| project(xyz(p), self.projection));
            let mut min = point.unwrap_or([f64::INFINITY; 2]);
            let mut max = point.unwrap_or([f64::NEG_INFINITY; 2]);
            for s in self.output_segments.iter().filter(visible) {
                for p in [s.a, s.b] {
                    let p = project(p, self.projection);
                    for i in 0..2 { min[i] = min[i].min(p[i]); max[i] = max[i].max(p[i]); }
                }
            }
            let size = ui.available_size().max(egui::vec2(240.0, 180.0));
            let (response, painter) = ui.allocate_painter(size, egui::Sense::drag());
            let rect = response.rect.shrink(14.0);
            painter.rect_filled(response.rect, 4.0, egui::Color32::from_rgb(14, 20, 29));
            if !min[0].is_finite() { return; }
            if response.dragged() { self.pan += ui.input(|i| i.pointer.delta()); }
            if response.hovered() {
                self.zoom = (self.zoom * ui.input(|i| (i.smooth_scroll_delta.y as f64 * 0.002).exp())).clamp(0.01, 1000.0);
            }
            let center = [(min[0]+max[0])*0.5, (min[1]+max[1])*0.5];
            let scale = ((rect.width() as f64 / (max[0]-min[0]).max(1.0))
                .min(rect.height() as f64 / (max[1]-min[1]).max(1.0))) * self.zoom;
            let screen = |p| {
                let p = project(p, self.projection);
                rect.center() + self.pan + egui::vec2(((p[0]-center[0])*scale) as f32, (-(p[1]-center[1])*scale) as f32)
            };
            let painter = painter.with_clip_rect(response.rect);
            for s in self.output_segments.iter().filter(visible) {
                let selected = self.code_line() == Some(s.movement);
                let color = if selected { egui::Color32::YELLOW } else if s.cutting {
                    egui::Color32::from_rgb(255, 155, 40)
                } else if s.fly { egui::Color32::from_rgb(190, 95, 255) } else { egui::Color32::from_rgb(50, 160, 245) };
                painter.line_segment([screen(s.a), screen(s.b)], egui::Stroke::new(if selected {3.0} else {1.2}, color));
            }
            if let Some(pose) = pose {
            let head=screen(xyz(pose));
            if display.toolhead { painter.circle_filled(head,4.0,egui::Color32::LIGHT_RED); }
            if display.tool_direction {
                let d=project([0.0,0.0,-1.0],self.projection);
                let direction=egui::vec2(d[0] as f32,-d[1] as f32);
                if direction.length_sq()>1e-6 {
                    painter.arrow(head,direction.normalized()*32.0,egui::Stroke::new(2.0,egui::Color32::LIGHT_RED));
                } else {
                    painter.circle_stroke(head,7.0,egui::Stroke::new(1.5,egui::Color32::LIGHT_RED));
                    for d in [egui::vec2(4.0,4.0),egui::vec2(4.0,-4.0)] {
                        painter.line_segment([head-d,head+d],egui::Stroke::new(1.5,egui::Color32::LIGHT_RED));
                    }
                }
            }
            }
        });
        self.open = open;
        locate
    }
}

fn project(p: [f64; 3], plane: usize) -> [f64; 2] {
    match plane {
        0 => [p[0], p[1]],
        1 => [p[0], p[2]],
        2 => [p[1], p[2]],
        _ => [
            (p[0] - p[1]) * std::f64::consts::FRAC_1_SQRT_2,
            p[2] - (p[0] + p[1]) * 0.5,
        ],
    }
}

fn xyz(p: MachinePose) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn movement_label(kind: MachineMoveKind) -> &'static str {
    match kind {
        MachineMoveKind::Rapid => "安全空移",
        MachineMoveKind::FlyTransfer => "飞扫关光连接",
        _ => "切削",
    }
}

pub(crate) fn workpiece(p: [f64; 3], angle: f64, center: Option<[f64; 2]>) -> [f64; 3] {
    let Some([cy, cz]) = center else {
        return p;
    };
    let (sin, cos) = angle.to_radians().sin_cos();
    [
        p[0],
        cy + (p[1] - cy) * cos + (p[2] - cz) * sin,
        cz - (p[1] - cy) * sin + (p[2] - cz) * cos,
    ]
}

fn plot_segments(trajectory: &MachineTrajectory) -> Vec<Segment> {
    let mut result = Vec::new();
    for (i, pair) in trajectory.moves.windows(2).enumerate() {
        let range = trajectory.unit_ranges.partition_point(|r| r.end <= i + 1);
        let order = trajectory.unit_ranges.get(range).map(|r| r.order);
        append_segments(
            &mut result,
            pair[0].pose,
            pair[1].pose,
            pair[1].kind,
            i + 1,
            order,
            range,
        );
    }
    result
}

fn plot_output(program: &crate::gcode_program::Program) -> Vec<Segment> {
    let mut result = Vec::new();
    for step in &program.steps {
        let Some(from) = step.from else {
            continue;
        };
        let origin = program.lines[step.line].origin;
        let order = origin.range.map(|i| program.ranges[i].order);
        append_segments(
            &mut result,
            from,
            step.to,
            step.kind,
            step.line,
            order,
            origin.range.unwrap_or(usize::MAX),
        );
    }
    result
}

fn append_segments(
    result: &mut Vec<Segment>,
    start_pose: MachinePose,
    end_pose: MachinePose,
    kind: MachineMoveKind,
    movement: usize,
    order: Option<u32>,
    range: usize,
) {
    let start = xyz(start_pose);
    let end = xyz(end_pose);
    let arc = if let MachineMoveKind::Arc {
        plane,
        center,
        clockwise,
    } = kind
    {
        let (u, v, w) = match plane {
            ArcPlane::XY => (0, 1, 2),
            ArcPlane::XZ => (0, 2, 1),
            ArcPlane::YZ => (1, 2, 0),
        };
        let radius = (start[u] - center[u]).hypot(start[v] - center[v]);
        let a = (start[v] - center[v]).atan2(start[u] - center[u]);
        let b = (end[v] - center[v]).atan2(end[u] - center[u]);
        let mut delta = if clockwise {
            -(a - b).rem_euclid(std::f64::consts::TAU)
        } else {
            (b - a).rem_euclid(std::f64::consts::TAU)
        };
        if delta.abs() < 1e-10 {
            delta = if clockwise {
                -std::f64::consts::TAU
            } else {
                std::f64::consts::TAU
            };
        }
        Some((u, v, w, center, radius, a, delta))
    } else {
        None
    };
    let angle_steps = ((end_pose.a - start_pose.a).abs() / 2.0).ceil();
    let arc_steps = arc.map_or(1.0, |a| (a.6.abs() / 2.0_f64.to_radians()).ceil());
    let steps = angle_steps.max(arc_steps).clamp(1.0, 4096.0) as usize;
    let mut previous = start;
    let mut previous_angle = start_pose.a;
    for j in 1..=steps {
        let t = j as f64 / steps as f64;
        let mut p = std::array::from_fn(|k| start[k] + (end[k] - start[k]) * t);
        if let Some((u, v, w, center, radius, a, delta)) = arc {
            p[u] = center[u] + radius * (a + delta * t).cos();
            p[v] = center[v] + radius * (a + delta * t).sin();
            p[w] = start[w] + (end[w] - start[w]) * t;
        }
        if j == steps {
            p = end;
        }
        let angle = start_pose.a + (end_pose.a - start_pose.a) * t;
        result.push(Segment {
            a: previous,
            b: p,
            movement,
            cutting: kind.is_cutting(),
            fly: kind == MachineMoveKind::FlyTransfer,
            angles: [previous_angle, angle],
            order,
            range,
        });
        previous = p;
        previous_angle = angle;
    }
}
