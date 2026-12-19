//! CAM ribbon, machining tree and contextual inspector. All edits share formal transactions.
use std::collections::{BTreeMap, BTreeSet};

use bevy_egui::egui;

use crate::{
    CamAnalysisUiAction, SelectionState, ViewerState,
    cam::UnitId,
    cam_analysis::{OrderEdit, PlanUnit},
    ui_theme,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum LeftPane {
    Section,
    Arrangement,
    #[default]
    Tree,
}

pub struct Controls {
    pub sidebar_open: bool,
    pub properties_open: bool,
    pub code_open: bool,
    pane: LeftPane,
    pub canvas: Option<egui::Rect>,
    last_selection: BTreeSet<UnitId>,
    reveal: Option<UnitId>,
    session: u64,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            sidebar_open: true,
            properties_open: false,
            code_open: true,
            pane: LeftPane::Tree,
            canvas: None,
            last_selection: BTreeSet::new(),
            reveal: None,
            session: 0,
        }
    }
}

pub enum Command {
    Analysis(CamAnalysisUiAction),
    Z(BTreeSet<UnitId>),
    Inherit(BTreeSet<UnitId>),
    Undo,
    Redo,
    Locate(BTreeSet<UnitId>),
    Source(BTreeSet<UnitId>),
    Context(egui::Pos2, BTreeSet<UnitId>),
    Step(usize),
    CodeLine(usize),
    Fit,
    Iso,
    Top,
    Clear,
    Settings,
    EndFace(BTreeSet<UnitId>),
    Reverse(BTreeSet<UnitId>),
    Reset(crate::cam_manual::Reset,Option<BTreeSet<UnitId>>),
    GCode,
    Export,
    Validate,
    Rebuild,
}

fn button(ui: &mut egui::Ui, enabled: bool, icon: &str, text: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| crate::cad_workspace::button(ui, icon, text))
        .inner
        .clicked()
}

fn editing_available(state: &ViewerState) -> bool {
    state.drawing.is_some()
        && state.derived.sources_current()
        && !state.cam_parameters.blocking()
        && !state.gcode_settings_open
        && !state.file_ui.report_open
        && !state.performance.open
}

fn panel(ui: &mut egui::Ui, title: &str, width: f32, body: impl FnOnce(&mut egui::Ui)) {
    let width = width.min(ui.max_rect().width());
    let inner = (width - 12.0).max(0.0);
    let response = ui
        .allocate_ui_with_layout(
            egui::vec2(width, 84.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::Frame::new()
                    .fill(ui_theme::SURFACE)
                    .stroke(egui::Stroke::new(1.0, ui_theme::BORDER_SOFT))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(inner);
                        ui.set_min_height(84.0);
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                        body(ui);
                    });
            },
        )
        .response;
    response.on_hover_text(title);
}

pub fn ribbon(
    ui: &mut egui::Ui,
    state: &mut ViewerState,
    selection: &SelectionState,
) -> Vec<Command> {
    let mut commands = Vec::new();
    let ready = editing_available(state);
    let selected = ready && !selection.cam_selected.is_empty();
    let mut rotation_menu_open = false;
    let mut manual_menu_open = false;
    ui.with_layout(
        egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
        |ui| {
        panel(ui, "加工单元", 216.0, |ui| {
            unit_buttons(ui, state, selection, ready, &mut commands);
            ui.add_enabled_ui(ready,|ui| {
                if let Some(kind) = crate::cam_manual::menu(ui,state,None) { commands.push(Command::Reset(kind,None)); }
                manual_menu_open=ui.ctx().any_popup_open();
            });
        });
        panel(ui, "修正与历史", 236.0, |ui| {
            correction_buttons(ui, state, selection, selected, ready, &mut commands)
        });
        panel(ui, "工艺", 252.0, |ui| {
            process_buttons(ui, state, ready, &mut commands, &mut rotation_menu_open)
        });
        panel(ui, "显示", 236.0, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Err(error) = state
                    .cam_workspace
                    .display
                    .menu(ui, &mut state.cam_workspace.menu_open)
                {
                    crate::push_message(state, error);
                }
                if button(ui, ready, "CAM_FIT", "适应全部") {
                    commands.push(Command::Fit);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.toggle_value(&mut state.cam_workspace.ui.sidebar_open, "左侧面板");
                if ui
                    .toggle_value(&mut state.cam_workspace.ui.properties_open, "单元属性")
                    .changed()
                    && state.cam_workspace.ui.properties_open
                {
                    state.cam_workspace.ui.code_open = false;
                }
                if ui
                    .toggle_value(&mut state.cam_workspace.ui.code_open, "G 代码")
                    .changed()
                    && state.cam_workspace.ui.code_open
                {
                    state.cam_workspace.ui.properties_open = false;
                }
            });
        });
        panel(ui, "后处理", 260.0, |ui| {
            output_buttons(ui, ready, &mut commands)
        });
        },
    );
    state.cam_workspace.menu_open |= rotation_menu_open || manual_menu_open;
    commands
}

fn unit_buttons(
    ui: &mut egui::Ui,
    _state: &ViewerState,
    selection: &SelectionState,
    ready: bool,
    commands: &mut Vec<Command>,
) {
    let units = &selection.cam_selected;
    let columns = if ui.available_width() < 200.0 { 1 } else { 2 };
    egui::Grid::new("cam_unit_actions")
        .num_columns(columns)
        .show(ui, |ui| {
            for (i, (icon, label, command)) in [
                ("CAM_FIT", "定位所选", Command::Locate(units.clone())),
                ("CAM_TREE", "源图元", Command::Source(units.clone())),
                ("CAM_TREE", "加工安排", Command::Settings),
                ("CAM_TREE", "取消选择", Command::Clear),
            ]
            .into_iter()
            .enumerate()
            {
                let enabled = match command {
                    Command::Locate(_) | Command::Source(_) => ready && !units.is_empty(),
                    Command::Clear => true,
                    _ => ready,
                };
                if button(ui, enabled, icon, label) {
                    commands.push(command);
                }
                if columns == 1 || i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
}

fn correction_buttons(
    ui: &mut egui::Ui,
    state: &ViewerState,
    selection: &SelectionState,
    selected: bool,
    ready: bool,
    commands: &mut Vec<Command>,
) {
    let overrides = selection
        .cam_selected
        .iter()
        .any(|id| state.analysis.z_overrides.contains_key(id));
    let columns = if ui.available_width() < 200.0 { 1 } else { 2 };
    egui::Grid::new("cam_correction_actions")
        .num_columns(columns)
        .show(ui, |ui| {
            for (i, (icon, label, enabled, command)) in [
                (
                    "CAM_Z",
                    "Z 修正…",
                    selected,
                    Command::Z(selection.cam_selected.clone()),
                ),
                (
                    "CAM_Z",
                    "恢复默认 Z",
                    selected && overrides,
                    Command::Inherit(selection.cam_selected.clone()),
                ),
                (
                    "CAM_UNDO",
                    "撤销",
                    ready && state.cam_parameters.can_undo(),
                    Command::Undo,
                ),
                (
                    "CAM_REDO",
                    "重做",
                    ready && state.cam_parameters.can_redo(),
                    Command::Redo,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if button(ui, enabled, icon, label) {
                    commands.push(command);
                }
                if columns == 1 || i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
}

fn process_buttons(
    ui: &mut egui::Ui,
    state: &ViewerState,
    ready: bool,
    commands: &mut Vec<Command>,
    menu_open: &mut bool,
) {
    let columns = if ui.available_width() < 220.0 { 1 } else { 2 };
    egui::Grid::new("cam_process_actions")
        .num_columns(columns)
        .show(ui, |ui| {
            let mut lazy = state.analysis.lazy_rotation;
            if ui
                .add_enabled(ready, egui::Checkbox::new(&mut lazy, "懒旋转"))
                .changed()
            {
                commands.push(Command::Analysis(CamAnalysisUiAction {
                    set_lazy_rotation: Some(lazy),
                    ..Default::default()
                }));
            }
            if columns == 1 {
                ui.end_row();
            }
            let mut direction = state.analysis.rotation_direction;
            let before = direction;
            ui.add_enabled_ui(ready, |ui| {
                *menu_open = egui::ComboBox::from_id_salt("cam_rotation_direction")
                    .selected_text(match direction {
                        crate::cam_analysis::RotationDirection::CounterClockwise => "逆时针",
                        crate::cam_analysis::RotationDirection::Clockwise => "顺时针",
                    })
                    .width(112.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut direction,
                            crate::cam_analysis::RotationDirection::CounterClockwise,
                            "逆时针",
                        );
                        ui.selectable_value(
                            &mut direction,
                            crate::cam_analysis::RotationDirection::Clockwise,
                            "顺时针",
                        );
                    })
                    .inner
                    .is_some();
            });
            if direction != before {
                commands.push(Command::Analysis(CamAnalysisUiAction {
                    set_rotation_direction: Some(direction),
                    ..Default::default()
                }));
            }
            ui.end_row();
            let mut fly = state.gcode_profile.fly;
            let changed = ui
                .add_enabled(ready, egui::Checkbox::new(&mut fly.enabled, "通用往返飞扫"))
                .on_hover_text("存在人工方向、起点或顺序的成品组优先保留人工设置，使用普通加工。")
                .changed();
            if columns == 1 {
                ui.end_row();
            }
            let rectangle_changed = ui
                .add_enabled(
                    ready,
                    egui::Checkbox::new(&mut fly.rectangular_enabled, "矩形三段飞扫"),
                )
                .on_hover_text("批内与三阶段之间关光直连、不额外抬刀；存在人工方向、起点或顺序的组使用普通加工。详细参数见 G 代码配置")
                .changed();
            if changed || rectangle_changed {
                commands.push(Command::Analysis(CamAnalysisUiAction {
                    fly: Some(fly),
                    ..Default::default()
                }));
            }
            ui.end_row();
        });
}

fn output_buttons(ui: &mut egui::Ui, ready: bool, commands: &mut Vec<Command>) {
    let columns = if ui.available_width() < 224.0 { 1 } else { 2 };
    egui::Grid::new("cam_output_actions")
        .num_columns(columns)
        .show(ui, |ui| {
            for (i, (icon, label, command)) in [
                ("CAM_CODE", "G代码配置…", Command::GCode),
                ("CAM_CODE", "校验并导出…", Command::Export),
                ("CAM_CODE", "校验代码", Command::Validate),
                ("CAM_TREE", "重算刀路", Command::Rebuild),
            ]
            .into_iter()
            .enumerate()
            {
                if button(ui, ready || matches!(command, Command::GCode), icon, label) {
                    commands.push(command);
                }
                if columns == 1 || i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
}

pub fn panels(
    root: &mut egui::Ui,
    state: &mut ViewerState,
    selection: &mut SelectionState,
    commands: &mut Vec<Command>,
) -> Vec<egui::Rect> {
    let ui_state = &mut state.cam_workspace.ui;
    if ui_state.session != state.load_version {
        ui_state.session = state.load_version;
        ui_state.last_selection.clear();
        ui_state.reveal = None;
    }
    if ui_state.last_selection != selection.cam_selected {
        ui_state.reveal = selection
            .cam_selected
            .difference(&ui_state.last_selection)
            .next()
            .copied()
            .or_else(|| selection.cam_selected.first().copied());
        ui_state.last_selection = selection.cam_selected.clone();
        if !selection.cam_selected.is_empty() && !ui_state.code_open {
            ui_state.properties_open = true;
        }
    }
    let max_width = (root.ctx().viewport_rect().width() * 0.32).max(220.0);
    let mut rects = Vec::new();
    let mut open = state.cam_workspace.ui.sidebar_open;
    let mut close = false;
    let mut revealed = false;
    if let Some(panel) = egui::Panel::left("cam_machining_tree")
        .default_size(300.0)
        .min_size(220.0)
        .max_size(max_width)
        .resizable(true)
        .show_collapsible(root, &mut open, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (pane, label) in [
                    (LeftPane::Section, "截面"),
                    (LeftPane::Arrangement, "加工安排"),
                    (LeftPane::Tree, "加工树"),
                ] {
                    ui.selectable_value(&mut state.cam_workspace.ui.pane, pane, label);
                }
                close = ui.small_button("×").on_hover_text("收起左侧面板").clicked();
            });
            status(ui, state, commands);
            if !selection.reorder_clicks.is_empty() {
                ui.small(format!(
                    "已点选 {} / {} · 顺序实时更新",
                    selection.reorder_clicks.len(),
                    selection.cam_selected.len()
                ));
            }
            ui.separator();
            let ready = editing_available(state);
            let pane = state.cam_workspace.ui.pane;
            ui.add_enabled_ui(ready, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("cam_left_scroll", pane))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match pane {
                        LeftPane::Section => {
                            if let Some(action) = crate::cam_setup::section(ui, state) {
                                commands.push(Command::Analysis(action));
                            }
                        }
                        LeftPane::Arrangement => {
                            if let Some(action) = crate::cam_setup::arrangements(ui, state) {
                                commands.push(Command::Analysis(action));
                            }
                            ui.separator();
                            execution_list(ui, state, selection, commands, &mut revealed);
                        }
                        LeftPane::Tree => {
                            ui.small("点击选择 · 双击定位 · 右键编辑");
                            plan_groups(ui, state, selection, commands, &mut revealed);
                        }
                    });
            });
        })
    {
        rects.push(panel.response.rect);
    }
    state.cam_workspace.ui.sidebar_open = open && !close;
    if revealed {
        state.cam_workspace.ui.reveal = None;
    }
    let mut open = state.cam_workspace.ui.properties_open || state.cam_workspace.ui.code_open;
    let mut close = false;
    if let Some(panel) = egui::Panel::right("cam_unit_properties")
        .default_size(400.0)
        .min_size(180.0)
        .max_size((root.ctx().viewport_rect().width() * 0.38).max(180.0))
        .resizable(true)
        .show_collapsible(root, &mut open, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(state.cam_workspace.ui.properties_open, "单元属性")
                    .clicked()
                {
                    state.cam_workspace.ui.properties_open = true;
                    state.cam_workspace.ui.code_open = false;
                }
                if ui
                    .selectable_label(state.cam_workspace.ui.code_open, "G 代码")
                    .clicked()
                {
                    state.cam_workspace.ui.properties_open = false;
                    state.cam_workspace.ui.code_open = true;
                }
                close = ui.small_button("收起 ×").clicked();
            });
            let ready = editing_available(state);
            ui.add_enabled_ui(ready, |ui| {
                if state.cam_workspace.ui.code_open {
                    crate::cam_code::ui(ui, state, commands);
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("cam_inspector_scroll")
                    .show(ui, |ui| inspector(ui, state, selection, commands));
            });
        })
    {
        rects.push(panel.response.rect);
    }
    if !open || close {
        state.cam_workspace.ui.properties_open = false;
        state.cam_workspace.ui.code_open = false;
    }
    state.cam_workspace.ui.canvas = Some(root.available_rect_before_wrap());
    rects
}

struct OrderDrag {
    version: (u64, crate::cam_sync::Inputs),
    units: BTreeSet<UnitId>,
}

fn execution_list(
    ui: &mut egui::Ui,
    state: &ViewerState,
    selection: &mut SelectionState,
    commands: &mut Vec<Command>,
    revealed: &mut bool,
) {
    let version = (state.load_version, state.derived.inputs);
    let rows: Vec<_> = state
        .analysis
        .plan
        .groups
        .iter()
        .flat_map(|group| group.units.iter().map(move |unit| (group.group_id, unit)))
        .collect();
    if rows.is_empty() {
        ui.weak("暂无加工单元");
        return;
    }
    ui.strong(if state.analysis.execution_order.is_empty() {
        "执行顺序"
    } else {
        "人工执行顺序"
    });
    ui.small("拖动 ≡ 到目标行上方或下方。拖动已选行可整批移动。");

    let top = ui.cursor().top();
    let height = ui.spacing().interact_size.y;
    let stride = height + ui.spacing().item_spacing.y;
    let clip = ui.clip_rect();
    let first = (((clip.top() - top) / stride).floor() as usize).min(rows.len());
    let end = (((clip.bottom() - top) / stride).ceil() as usize).clamp(first, rows.len());
    let part_ids: BTreeSet<_> = state
        .analysis
        .groups
        .iter()
        .filter(|group| group.left_section.is_some())
        .map(|group| group.id)
        .collect();
    if let Some(index) = state
        .cam_workspace
        .ui
        .reveal
        .and_then(|id| rows.iter().position(|(_, unit)| unit.unit_id == id))
    {
        let y = top + index as f32 * stride;
        ui.scroll_to_rect(
            egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), y..=y + height),
            Some(egui::Align::Center),
        );
        *revealed = true;
    }
    if egui::DragAndDrop::payload::<OrderDrag>(ui.ctx()).is_some_and(|drag| drag.version == version)
    {
        if let Some(pointer) = ui
            .ctx()
            .pointer_interact_pos()
            .filter(|p| clip.contains(*p))
        {
            let edge = 24.0;
            let bottom = top + rows.len() as f32 * stride - ui.spacing().item_spacing.y;
            let up = if top < clip.top() {
                (edge - (pointer.y - clip.top())).max(0.0)
            } else {
                0.0
            };
            let down = if bottom > clip.bottom() {
                (edge - (clip.bottom() - pointer.y)).max(0.0)
            } else {
                0.0
            };
            if up != down && pointer.y >= top {
                ui.scroll_with_delta_animation(
                    egui::vec2(0.0, (up - down) * 0.35),
                    egui::style::ScrollAnimation::none(),
                );
                ui.ctx().request_repaint();
            }
        }
    }

    ui.add_space(first as f32 * stride);
    for (index, &(group_id, unit)) in rows.iter().enumerate().take(end).skip(first) {
        let target = unit.unit_id;
        let response = ui
            .push_id(target.0, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_size(egui::vec2(ui.available_width(), height));
                    let handle = ui
                        .add(egui::Button::new("≡").sense(egui::Sense::drag()))
                        .on_hover_text("拖动调整执行顺序");
                    if handle.drag_started() {
                        let units = if selection.cam_selected.contains(&target) {
                            selection.cam_selected.clone()
                        } else {
                            [target].into_iter().collect()
                        };
                        handle.dnd_set_drag_payload(OrderDrag { version, units });
                    }
                    order_buttons(
                        ui,
                        target,
                        index.checked_sub(1).map(|i| rows[i].1.unit_id),
                        rows.get(index + 1).map(|(_, u)| u.unit_id),
                        commands,
                    );
                    if part_ids.contains(&group_id) {
                        ui.small(format!("成品 {}", group_id + 1));
                    }
                    row(ui, state, selection, unit, commands, revealed);
                })
                .response
            })
            .inner;
        if let Some(payload) = response
            .dnd_hover_payload::<OrderDrag>()
            .filter(|drag| drag.version == version && !drag.units.contains(&target))
        {
            let after = ui
                .ctx()
                .pointer_interact_pos()
                .is_some_and(|p| p.y > response.rect.center().y);
            let y = if after {
                response.rect.bottom()
            } else {
                response.rect.top()
            };
            ui.painter()
                .hline(response.rect.x_range(), y, ui.visuals().selection.stroke);
            if response.dnd_release_payload::<OrderDrag>().is_some() {
                commands.push(order_move(payload.units.clone(), target, after));
            }
        }
    }
    ui.add_space((rows.len() - end) as f32 * stride);
}

fn order_move(units: BTreeSet<UnitId>, target: UnitId, after: bool) -> Command {
    Command::Analysis(CamAnalysisUiAction {
        order_edit: Some(OrderEdit::Move {
            units,
            target,
            after,
        }),
        ..Default::default()
    })
}

fn order_buttons(
    ui: &mut egui::Ui,
    unit: UnitId,
    previous: Option<UnitId>,
    next: Option<UnitId>,
    commands: &mut Vec<Command>,
) {
    for (label, neighbor, after, hint) in [
        ("↑", previous, false, "提前一位"),
        ("↓", next, true, "推迟一位"),
    ] {
        if ui
            .add_enabled(neighbor.is_some(), egui::Button::new(label).small())
            .on_hover_text(hint)
            .clicked()
        {
            if let Some(target) = neighbor {
                commands.push(order_move([unit].into_iter().collect(), target, after));
            }
        }
    }
}

fn plan_groups(
    ui: &mut egui::Ui,
    state: &ViewerState,
    selection: &mut SelectionState,
    commands: &mut Vec<Command>,
    revealed: &mut bool,
) {
    if state.analysis.plan.groups.is_empty() {
        ui.weak("暂无加工安排，请打开图纸或检查端面设置。");
    }
    let mut units_by_group = BTreeMap::<_, Vec<_>>::new();
    for group in &state.analysis.plan.groups {
        units_by_group.entry(group.group_id).or_default().extend(&group.units);
    }
    for group in &state.analysis.plan.groups {
        let Some(units) = units_by_group.remove(&group.group_id) else {
            continue;
        };
        let is_part = state
            .analysis
            .groups
            .iter()
            .any(|g| g.id == group.group_id && g.left_section.is_some());
        if !is_part && units.len() == 1 {
            ui.horizontal(|ui| {
                ui.weak(if units[0].machining_cut { "修边/未配对" } else { "组外" });
                row(ui, state, selection, units[0], commands, revealed);
            });
            continue;
        }
        let title = format!(
            "{} {} · {} 单元",
            if is_part {
                "成品段"
            } else {
                "组外/修边"
            },
            group.group_id + 1,
            units.len()
        );
        let reveal = state.cam_workspace.ui.reveal;
        let contains = reveal.is_some_and(|id| units.iter().any(|u| u.unit_id == id));
        let header = egui::CollapsingHeader::new(title)
            .id_salt(("cam_tree_group", state.load_version, group.group_id))
            .default_open(state.analysis.plan.groups.len() == 1)
            .open(contains.then_some(true))
            .show(ui, |ui| {
                let range = ui.small(format!("X {:.3} … {:.3}", group.x_start, group.x_end));
                if let Some(interval) = state
                    .analysis
                    .intervals
                    .iter()
                    .find(|interval| interval.id == group.group_id)
                {
                    range.on_hover_text(format!(
                        "加工范围 X {:.3} … {:.3}\n普通加工 {} 个单元（不含端面）",
                        interval.x_start,
                        interval.x_end,
                        interval.units.len()
                    ));
                }
                if ui.small_button("选择本组").clicked() {
                    choose(
                        ui,
                        &mut selection.cam_selected,
                        units.iter().map(|u| u.unit_id).collect(),
                    );
                }
                if let Some(part) = state
                    .analysis
                    .groups
                    .iter()
                    .find(|part| part.id == group.group_id)
                {
                    let section_label = |id| {
                        state
                            .analysis
                            .machining_sections
                            .iter()
                            .position(|s| Some(s.unit_id) == id)
                            .map(|index| format!("#{}", index + 1))
                            .unwrap_or_else(|| "—".into())
                    };
                    if part.left_section.is_some() || part.right_section.is_some() {
                        ui.small(format!(
                            "左端面 {} · 右端面 {}",
                            section_label(part.left_section),
                            section_label(part.right_section)
                        ));
                    }
                }
                for unit in units.iter().filter(|u| {
                    u.machining_cut
                        && state.analysis.end_cut_side(u.unit_id)
                            != crate::cam_analysis::EndCutSide::Right
                }) {
                    row(ui, state, selection, unit, commands, revealed);
                }
                let mut zones = BTreeSet::new();
                for unit in units.iter().filter(|u| !u.machining_cut) {
                    if !zones.insert(unit.zone) {
                        continue;
                    }
                    let zone_units: Vec<_> = units
                        .iter().copied()
                        .filter(|u| !u.machining_cut && u.zone == unit.zone)
                        .collect();
                    let contains = reveal.is_some_and(|id| zone_units.iter().any(|u| u.unit_id == id));
                    egui::CollapsingHeader::new(format!("{} · {}", unit.zone.label(), zone_units.len()))
                        .id_salt((
                            "cam_tree_zone",
                            state.load_version,
                            group.group_id,
                            unit.zone,
                        ))
                        .default_open(false)
                        .open(contains.then_some(true))
                        .show(ui, |ui| {
                            if ui.small_button("选择本区位").clicked() {
                                choose(
                                    ui,
                                    &mut selection.cam_selected,
                                    zone_units.iter().map(|u| u.unit_id).collect(),
                                );
                            }
                            for unit in zone_units {
                                row(ui, state, selection, unit, commands, revealed);
                            }
                        });
                }
                for unit in units.iter().filter(|u| {
                    u.machining_cut
                        && state.analysis.end_cut_side(u.unit_id)
                            == crate::cam_analysis::EndCutSide::Right
                }) {
                    row(ui, state, selection, unit, commands, revealed);
                }
            });
        if header.header_response.double_clicked() {
            commands.push(Command::Locate(
                units.iter().map(|u| u.unit_id).collect(),
            ));
        }
    }
    let planned: BTreeSet<_> = state
        .analysis
        .plan
        .groups
        .iter()
        .flat_map(|g| &g.units)
        .map(|u| u.unit_id)
        .collect();
    let unplanned: Vec<_> = state
        .cam
        .units
        .iter()
        .filter(|u| !planned.contains(&u.id))
        .collect();
    if !unplanned.is_empty() {
        egui::CollapsingHeader::new(format!("未编入计划 · {}", unplanned.len()))
            .id_salt(("cam_unplanned", state.load_version))
            .open(
                state
                    .cam_workspace
                    .ui
                    .reveal
                    .filter(|id| unplanned.iter().any(|u| u.id == *id))
                    .map(|_| true),
            )
            .default_open(true)
            .show(ui, |ui| {
                for unit in unplanned {
                    let response = ui.selectable_label(
                        selection.cam_selected.contains(&unit.id),
                        format!("单元 #{:08X}", unit.id.0 as u32),
                    );
                    select_response(ui, state, selection, &response, unit.id, commands);
                    if state.cam_workspace.ui.reveal == Some(unit.id) {
                        response.scroll_to_me(Some(egui::Align::Center));
                        *revealed = true;
                    }
                }
            });
    }
}

fn status(ui: &mut egui::Ui, state: &mut ViewerState, commands: &mut Vec<Command>) {
    if state.drawing.is_none() {
        ui.weak("请打开图纸");
        return;
    }
    if !state.derived.sources_current() {
        ui.colored_label(egui::Color32::YELLOW, "加工数据正在更新…");
    } else if state.derived.trajectory_current() {
        let status = ui.small("加工数据已更新");
        if let Some(trajectory) = &state.trajectory {
            status.on_hover_text(format!("{} 单元 · {} 切削段\n飞扫 {} 单元 / {} 加工段\n矩形三段 {} 批 / {} 单元\nA {:.2}° … {:.2}°", trajectory.unit_count, trajectory.cutting_move_count,
                trajectory.fly_unit_count, trajectory.fly_pass_count, trajectory.rectangle_batch_count, trajectory.rectangle_unit_count,
                trajectory.a_min, trajectory.a_max));
        }
    } else {
        ui.colored_label(egui::Color32::YELLOW, "刀路待重算");
    }
    if !state.project.native_project && crate::cad_project::machining_modified(state) {
        ui.small("加工安排/工艺尚未保存到项目");
    }
    if !state.analysis.pending_arrangements.is_empty() || !state.analysis.grouping_errors.is_empty()
    {
        if ui.button("加工安排需处理…").clicked() {
            commands.push(Command::Settings);
        }
    }
    if let Some(error) = &state.machining_error {
        ui.colored_label(egui::Color32::LIGHT_RED, error);
    }
    if let Some(error) = state
        .trajectory
        .as_ref()
        .and_then(|trajectory| trajectory.error.as_ref())
    {
        if state.machining_error.as_deref() != Some(error.as_str()) {
            ui.colored_label(egui::Color32::LIGHT_RED, error);
        }
    }
    if state
        .drawing
        .as_ref()
        .is_some_and(|d| d.document().import_report.has_omissions())
    {
        if ui
            .button("查看导入报告…")
            .on_hover_text("图纸导入时有对象跳过或解析提示")
            .clicked()
        {
            state.file_ui.report_open = true;
        }
    }
}

fn choose(ui: &egui::Ui, selected: &mut BTreeSet<UnitId>, units: BTreeSet<UnitId>) {
    let modifiers = ui.input(|i| i.modifiers);
    if modifiers.ctrl {
        for id in units {
            if !selected.remove(&id) {
                selected.insert(id);
            }
        }
    } else if modifiers.shift {
        selected.extend(units);
    } else {
        *selected = units;
    }
}

fn row(
    ui: &mut egui::Ui,
    state: &ViewerState,
    selection: &mut SelectionState,
    unit: &PlanUnit,
    commands: &mut Vec<Command>,
    revealed: &mut bool,
) {
    let role = if unit.machining_cut {
        state.analysis.end_cut_side(unit.unit_id).label()
    } else {
        unit.zone.label()
    };
    let response = ui
        .add(
            egui::Button::selectable(
                selection.cam_selected.contains(&unit.unit_id),
                format!("{} · {}", unit.order, role),
            )
            .truncate(),
        )
        .on_hover_text(format!(
            "单元 #{:016X}\n{} · 起点 X{:.3} Y{:.3} Z{:.3}",
            unit.unit_id.0,
            unit.zone.label(),
            unit.start_point[0],
            unit.start_point[1],
            unit.start_point[2]
        ));
    select_response(ui, state, selection, &response, unit.unit_id, commands);
    if state.cam_workspace.ui.reveal == Some(unit.unit_id) {
        response.scroll_to_me(Some(egui::Align::Center));
        *revealed = true;
    }
}

fn select_response(
    ui: &egui::Ui,
    _state: &ViewerState,
    selection: &mut SelectionState,
    response: &egui::Response,
    unit: UnitId,
    commands: &mut Vec<Command>,
) {
    if response.clicked() {
        choose(
            ui,
            &mut selection.cam_selected,
            [unit].into_iter().collect(),
        );
    }
    if response.double_clicked() {
        commands.push(Command::Locate([unit].into_iter().collect()));
    }
    if response.secondary_clicked() {
        let targets = if selection.cam_selected.contains(&unit) {
            selection.cam_selected.clone()
        } else {
            [unit].into_iter().collect()
        };
        if let Some(position) = response.interact_pointer_pos() {
            commands.push(Command::Context(position, targets));
        }
    }
}

fn inspector(
    ui: &mut egui::Ui,
    state: &mut ViewerState,
    selection: &SelectionState,
    commands: &mut Vec<Command>,
) {
    let units = &selection.cam_selected;
    if units.is_empty() {
        ui.weak("选择加工单元以查看属性；可点选、框选或从加工树选择。");
        return;
    }
    ui.strong(format!("已选择 {} 个单元", units.len()));
    let direction_count=units.iter().filter(|id|state.analysis.path_overrides.get(id).is_some_and(|c|c.direction.is_some())).count();
    let start_count=units.iter().filter(|id|state.analysis.path_overrides.get(id).is_some_and(|c|c.start.is_some())).count();
    ui.label(format!("人工方向 {direction_count} · 人工起点 {start_count}"));
    if direction_count>0 || start_count>0 {
        ui.small("人工刀路优先；所属成品组使用普通加工。右键可按类恢复自动。");
    }

    let ViewerState {
        cam_parameters,
        analysis,
        gcode_profile,
        ..
    } = state;
    cam_parameters.properties(ui, units, analysis, gcode_profile.machining_z_offset);
    if let Some(command) = context_actions(ui, state, units) {
        commands.push(command);
    }
    ui.separator();
    for (i, id) in units.iter().take(20).enumerate() {
        let Some(unit) = state.cam.unit(*id) else {
            continue;
        };
        let mut body = |ui: &mut egui::Ui| {
            let section = state
                .analysis
                .machining_sections
                .iter()
                .position(|s| s.boundary_units.contains(id));
            crate::cam_unit_info_ui(
                ui,
                unit,
                &state.machining,
                state.analysis.zone_profiles.get(id),
                section,
                state
                    .analysis
                    .machining_candidates
                    .iter()
                    .any(|c| c.unit_id == *id),
                "cam_inspector",
            );
            if state.derived.trajectory_current() {
                if let Some(trajectory) = &state.trajectory {
                    ui.label(format!(
                        "实际工艺：{}",
                        trajectory.unit_strategy(*id).unwrap_or("未编入轨迹")
                    ));
                    egui::CollapsingHeader::new("实际加工段 / 阶段")
                        .id_salt(("cam_phases", id))
                        .show(ui, |ui| {
                            for range in trajectory.unit_ranges.iter().filter(|r| r.unit_id == *id)
                            {
                                if ui
                                    .button(format!("{} · {}", range.order, range.process_label()))
                                    .clicked()
                                {
                                    commands.push(Command::Step(range.start));
                                }
                            }
                        });
                }
            } else {
                ui.weak("实际工艺：待更新");
            }
        };
        if units.len() == 1 {
            body(ui);
        } else {
            egui::CollapsingHeader::new(format!("{} · 单元 #{:08X}", i + 1, id.0 as u32))
                .id_salt(("cam_inspector", id))
                .show(ui, body);
        }
    }
    if units.len() > 20 {
        ui.small("仅展开前 20 个详情；批量操作仍作用于全部所选单元。");
    }
}

pub fn context_actions(
    ui: &mut egui::Ui,
    state: &ViewerState,
    units: &BTreeSet<UnitId>,
) -> Option<Command> {
    let mut command = None;
    if ui.add_enabled(!units.is_empty(),egui::Button::new("反转加工方向（画布双击）")).clicked() {command=Some(Command::Reverse(units.clone()));}
    if let Some(kind)=crate::cam_manual::menu(ui,state,Some(units)) {command=Some(Command::Reset(kind,Some(units.clone())));}
    ui.weak("拖动画布红箭头设置起点；开放链选端点。");
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!units.is_empty(), egui::Button::new("定位所选"))
            .clicked()
        {
            command = Some(Command::Locate(units.clone()));
        }
        if ui
            .add_enabled(!units.is_empty(), egui::Button::new("查看源 CAD"))
            .clicked()
        {
            command = Some(Command::Source(units.clone()));
        }
    });
    let section_ids: BTreeSet<_> = state
        .analysis
        .machining_sections
        .iter()
        .flat_map(|s| s.boundary_units.iter().copied())
        .collect();
    let closed = !units.is_empty()
        && units
            .iter()
            .all(|id| state.analysis.recognition_closed(&state.machining,&state.cam,*id));
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!units.is_empty() && state.analysis.tube_section.is_some(),egui::Button::new("作为同一个端面…")).clicked() {
            command = Some(Command::EndFace(units.clone()));
        }
        if ui
            .add_enabled(
                closed && state.analysis.tube_section.is_some(),
                egui::Button::new("设为断面"),
            )
            .clicked()
        {
            command = Some(Command::Analysis(CamAnalysisUiAction {
                batch_sections: Some((units.clone(), true)),
                ..Default::default()
            }));
        }
        if ui
            .add_enabled(
                units.iter().any(|id| section_ids.contains(id)),
                egui::Button::new("取消断面"),
            )
            .clicked()
        {
            command = Some(Command::Analysis(CamAnalysisUiAction {
                batch_sections: Some((units.clone(), false)),
                ..Default::default()
            }));
        }
    });
    if ui
        .add_enabled(
            units.iter().any(|id| section_ids.contains(id)),
            egui::Button::new("所选断面仅作修边"),
        )
        .clicked()
    {
        command = Some(Command::Analysis(CamAnalysisUiAction {
            batch_trims: Some((units.clone(), true)),
            ..Default::default()
        }));
    }
    if ui
        .add_enabled(
            units
                .iter()
                .any(|id| state.analysis.section_for_unit(*id).is_some_and(|s|state.analysis.trim_sections.contains(&s.unit_id))),
            egui::Button::new("取消仅修边"),
        )
        .clicked()
    {
        command = Some(Command::Analysis(CamAnalysisUiAction {
            batch_trims: Some((units.clone(), false)),
            ..Default::default()
        }));
    }
    let mut sections: Vec<_> = state
        .analysis
        .machining_sections
        .iter()
        .filter(|s| s.boundary_units.iter().any(|id| units.contains(id)))
        .collect();
    sections.sort_by(|a, b| a.x_min.total_cmp(&b.x_min));
    if ui
        .add_enabled(
            sections.len() == 2,
            egui::Button::new("配对为成品段"),
        )
        .clicked()
    {
        command = Some(Command::Analysis(CamAnalysisUiAction {
            pair_sections: Some((sections[0].unit_id, sections[1].unit_id)),
            ..Default::default()
        }));
    }
    if units.len() == 1 {
        let id = *units.first().unwrap();
        let mut previous = None;
        let mut sequence = state.analysis.plan.units();
        while let Some(unit) = sequence.next() {
            if unit.unit_id == id {
                ui.horizontal(|ui| {
                    ui.label("顺序");
                    let mut moves = Vec::new();
                    order_buttons(ui, id, previous, sequence.next().map(|u| u.unit_id), &mut moves);
                    if let Some(movement) = moves.pop() {
                        command = Some(movement);
                    }
                });
                break;
            }
            previous = Some(unit.unit_id);
        }
    }
    if units.is_empty() {
        ui.horizontal(|ui| {
            if ui.button("适应全部").clicked() {
                command = Some(Command::Fit);
            }
            if ui.button("等轴测").clicked() {
                command = Some(Command::Iso);
            }
            if ui.button("俯视").clicked() {
                command = Some(Command::Top);
            }
        });
    }
    if ui.button("取消选择").clicked() {
        command = Some(Command::Clear);
    }
    command
}

pub fn execute(
    state: &mut ViewerState,
    selection: &mut SelectionState,
    space: &mut crate::SpaceState,
    camera: &mut crate::CameraRig,
    context: &egui::Context,
    command: Command,
) {
    if !crate::licensing::require(state) {
        return;
    }
    let ready = state.derived.sources_current();
    match command {
        Command::Analysis(action) if ready => {
            let locate = action.locate_unit;
            crate::apply_cam_analysis(state, action);
            if let Some(id) = locate {
                execute(
                    state,
                    selection,
                    space,
                    camera,
                    context,
                    Command::Locate([id].into_iter().collect()),
                );
            }
        }
        Command::Z(units) if ready => state.cam_parameters.begin(
            &units,
            &state.analysis,
            state.gcode_profile.machining_z_offset,
        ),
        Command::Inherit(units) if ready => crate::cam_parameters::restore_default(state, units),
        Command::Undo if ready => crate::cam_parameters::history(state, false),
        Command::Redo if ready => crate::cam_parameters::history(state, true),
        Command::Locate(units) if ready => {
            selection.cam_selected = units;
            crate::cam_workspace::prepare(state);
            if let Some((min, max)) = state
                .cam_workspace
                .selection_bounds(&state.cam, &selection.cam_selected)
            {
                crate::focus_bounds(
                    camera,
                    min,
                    max,
                    state
                        .cam_workspace
                        .ui
                        .canvas
                        .unwrap_or_else(|| context.viewport_rect()),
                );
            } else {
                let ids = selection
                    .cam_selected
                    .iter()
                    .filter_map(|id| state.cam.unit(*id))
                    .flat_map(|u| u.members.iter().copied())
                    .collect();
                crate::focus_entities(context, state, camera, &ids);
            }
            if state.derived.trajectory_current() {
                if let Some(start) = state.trajectory.as_ref().and_then(|t| {
                    t.unit_ranges
                        .iter()
                        .find(|r| selection.cam_selected.contains(&r.unit_id))
                        .map(|r| r.start)
                }) {
                    state
                        .trajectory_view
                        .focus_movement(start, state.program.as_deref());
                }
            }
        }
        Command::Source(units) if ready => {
            selection.cam_selected = units;
            crate::switch_space(space, selection, &state.cam, crate::SpaceMode::Cad);
            crate::focus_entities(context, state, camera, &selection.selected);
        }
        Command::Step(index) if state.derived.trajectory_current() => state
            .trajectory_view
            .focus_movement(index, state.program.as_deref()),
        Command::CodeLine(index) if ready && state.derived.trajectory_current() => {
            if let Some(program) = state.program.clone() {
                crate::cam_workspace::prepare(state);
                state.trajectory_view.focus_code_line(index, &program);
            }
        }
        Command::Context(position, units) if ready => {
            selection.cam_selected = units.clone();
            state.cam_parameters.open_context(position, units);
        }
        Command::Fit => {
            crate::cam_workspace::prepare(state);
            let units = state.cam.units.iter().map(|u| u.id).collect();
            let mut min = [f64::INFINITY; 3];
            let mut max = [f64::NEG_INFINITY; 3];
            let mut include = |p: [f64; 3]| {
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            };
            if let Some((a, b)) = state.cam_workspace.selection_bounds(&state.cam, &units) {
                include(a);
                include(b);
            }
            let display = &state.cam_workspace.display;
            if display.original {
                let texts: BTreeSet<_> = state
                    .display
                    .entities
                    .iter()
                    .filter(|e| e.kind == "TEXT")
                    .map(|e| e.id)
                    .collect();
                for path in state
                    .display
                    .paths
                    .iter()
                    .filter(|p| p.visible && !texts.contains(&p.entity_id))
                {
                    for p in &path.points {
                        include(*p);
                    }
                }
            }
            let center = state
                .analysis
                .tube_section
                .as_ref()
                .map(|s| [s.center_y, s.center_z]);
            if let Some((a, b)) =
                state
                    .trajectory_view
                    .overlay_bounds(state.trajectory.as_ref(), display, center)
            {
                include(a);
                include(b);
            }
            if min[0].is_finite() {
                crate::focus_bounds(
                    camera,
                    min,
                    max,
                    state
                        .cam_workspace
                        .ui
                        .canvas
                        .unwrap_or_else(|| context.viewport_rect()),
                );
            }
        }
        Command::Iso => {
            camera.yaw = -crate::FRAC_PI_4;
            camera.pitch = 0.55;
        }
        Command::Top => {
            camera.yaw = 0.0;
            camera.pitch = 1.55;
        }
        Command::Clear => {
            selection.cam_selected.clear();
            selection.reorder_clicks.clear();
        }
        Command::Settings => {
            state.cam_parameters.dismiss();
            state.cam_workspace.ui.sidebar_open = true;
            state.cam_workspace.ui.pane = LeftPane::Arrangement;
        }
        Command::Reverse(units) => crate::cam_manual::reverse_units(state,&units),
        Command::Reset(kind,units) => crate::cam_manual::reset(state,kind,units),
        Command::EndFace(units) => {
            if let Some(tube)=&state.analysis.tube_section {
                match crate::cam_end::Editor::new(units,&state.machining,&state.cam,tube) {
                    Ok(editor)=>{state.cam_parameters.dismiss();state.cam_parameters.end_editor=Some(editor);}
                    Err(error)=>crate::push_message(state,error),
                }
            }
        }
        Command::GCode => {
            state.cam_parameters.dismiss();
            state.gcode_settings_open = true;
        }
        Command::Export if ready => crate::export_gcode_file(state),
        Command::Validate if ready => {
            match crate::gcode_config_action(state, crate::GCodeConfigAction::Validate) {
                Ok(Some(message)) => crate::push_message(state, message),
                Err(error) => crate::push_message(state, error),
                _ => {}
            }
        }
        Command::Rebuild if ready => crate::rebuild_state_trajectory(state),
        _ => {}
    }
}
