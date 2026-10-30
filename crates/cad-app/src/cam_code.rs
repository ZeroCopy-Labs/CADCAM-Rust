//! Read-only, virtualized view of the exact generated output.
use bevy_egui::egui;

use crate::{cam_sync::Inputs, cam_ui::Command, gcode_program::LineKind, ViewerState};

pub struct View {
    follow: bool,
    last_line: Option<usize>,
    version: Option<(u64, Inputs)>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            follow: true,
            last_line: None,
            version: None,
        }
    }
}

pub fn ui(ui: &mut egui::Ui, state: &mut ViewerState, commands: &mut Vec<Command>) {
    crate::cam_workspace::prepare(state);
    let program = state
        .program
        .as_ref()
        .filter(|_| state.derived.trajectory_current())
        .cloned();
    let Some(program) = program else {
        state.code_view.version = None;
        state.code_view.last_line = None;
        ui.weak("G 代码待生成；修改输入后旧结果会隐藏。");
        if let Some(error) = state.trajectory.as_ref().and_then(|t| t.error.as_ref()) {
            ui.colored_label(egui::Color32::LIGHT_RED, error);
        }
        if ui.button("重新计算").clicked() {
            commands.push(Command::Rebuild);
        }
        return;
    };
    let view = &mut state.code_view;
    let version = Some((state.load_version, state.derived.inputs));
    if view.version != version {
        view.version = version;
        view.last_line = None;
    }
    let active = state.trajectory_view.active_line(&program);
    let mut locate = false;
    ui.horizontal(|ui| {
        ui.label(format!("{} 行", program.lines.len()));
        ui.checkbox(&mut view.follow, "跟随定位");
        locate = ui.small_button("当前行").clicked();
    });
    ui.small("最终导出文本 · 导出时校验 · 列表可横向滚动");
    if program.uninterpreted_count > 0 {
        ui.colored_label(
            egui::Color32::YELLOW,
            format!(
                "{} 行待解释；自定义模态可能使后续姿态不可确定",
                program.uninterpreted_count
            ),
        );
    }
    if let Some(index) = active {
        let line = &program.lines[index];
        ui.label(format!(
            "第 {} 行 · {}",
            index + 1,
            line.origin.block.label()
        ));
        ui.small(line.kind.label());
        if let Some(range) = line.origin.range.map(|i| program.ranges[i]) {
            ui.small(format!(
                "编号 {} · {} · {}",
                range.order,
                range.zone.label(),
                range.process_label()
            ));
        }
        if let Some(pose) = line.position.map(|i| program.steps[i].to) {
            ui.monospace(format!(
                "X {:.4} Y {:.4}\nZ {:.4} A {:.4}°",
                pose.x, pose.y, pose.z, pose.a
            ));
        } else {
            ui.weak("当前行无可确定的刀头姿态");
        }
    }
    ui.separator();
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let row_height =
        (ui.text_style_height(&egui::TextStyle::Monospace) + 4.0).max(ui.spacing().interact_size.y);
    let stride = row_height + ui.spacing().item_spacing.y;
    let mut scroll = egui::ScrollArea::both()
        .id_salt("cam_generated_code")
        .auto_shrink([false, false]);
    if locate || (view.follow && active != view.last_line) {
        if let Some(index) = active {
            scroll = scroll.vertical_scroll_offset(
                (index as f32 * stride - ui.available_height() * 0.35).max(0.0),
            );
        }
    }
    view.last_line = active;
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    scroll.show_rows(ui, row_height, program.lines.len(), |ui, rows| {
        for index in rows {
            let line = &program.lines[index];
            let color = if line.kind == LineKind::Uninterpreted {
                egui::Color32::YELLOW
            } else {
                ui.visuals().text_color()
            };
            let galley = ui.painter().layout_no_wrap(
                format!("{:>6}  {}", index + 1, program.line_text(index)),
                font.clone(),
                color,
            );
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().max(galley.size().x + 8.0), row_height),
                egui::Sense::click(),
            );
            if active == Some(index) {
                ui.painter()
                    .rect_filled(rect, 2.0, ui.visuals().selection.bg_fill);
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.bg_fill);
            }
            let position = rect.min + egui::vec2(4.0, (row_height - galley.size().y) * 0.5);
            ui.painter().galley(position, galley, color);
            if response.clicked() {
                commands.push(Command::CodeLine(index));
            }
            response.on_hover_text(format!(
                "{} · {}",
                line.origin.block.label(),
                line.kind.label()
            ));
        }
    });
}
