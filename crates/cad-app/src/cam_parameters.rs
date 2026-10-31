//! CAM parameter transactions, unit Z confirmation and shared context actions.
use std::collections::BTreeSet;

use bevy::prelude::*;
use bevy_egui::egui;

use crate::{cam::UnitId, cam_analysis::CamAnalysis, SelectionState, ViewerState};

#[derive(Default)]
pub struct Controls {
    context: Option<(egui::Pos2, BTreeSet<UnitId>)>,
    editor: Option<Editor>,
    pub end_editor: Option<crate::cam_end::Editor>,
    epoch: Option<(u64, u64, u64)>,
    undo: Vec<Change>,
    redo: Vec<Change>,
    baseline: Option<Snapshot>,
}

struct Editor {
    units: BTreeSet<UnitId>,
    height: f64,
}

#[derive(Clone, PartialEq)]
pub struct Snapshot {
    setup: crate::cam_analysis::MachiningSetup,
    fly: crate::cam_fly::FlyConfig,
}

struct Change {
    before: Snapshot,
    after: Snapshot,
    label: String,
}

enum Action {
    Set(BTreeSet<UnitId>, Option<f64>),
    Undo,
    Redo,
}

impl Controls {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn open_context(&mut self, position: egui::Pos2, units: BTreeSet<UnitId>) {
        self.context = Some((position, units));
    }

    pub fn dismiss(&mut self) {
        self.context = None;
        self.editor = None;
        self.end_editor = None;
    }

    pub fn blocking(&self) -> bool {
        self.context.is_some() || self.editor.is_some() || self.end_editor.is_some()
    }

    pub fn begin(&mut self, units: &BTreeSet<UnitId>, analysis: &CamAnalysis, default: f64) {
        if let Some(id) = units.first() {
            self.editor = Some(Editor {
                units: units.clone(),
                height: analysis.z_offset(*id, default),
            });
            self.context = None;
        }
    }

    pub fn properties(
        &mut self,
        ui: &mut egui::Ui,
        units: &BTreeSet<UnitId>,
        analysis: &CamAnalysis,
        default: f64,
    ) {
        if units.is_empty() {
            return;
        }
        ui.group(|ui| {
            let first = analysis.z_offset(*units.first().unwrap(), default);
            let same = units
                .iter()
                .all(|id| analysis.z_offset(*id, default) == first);
            let count = units
                .iter()
                .filter(|id| analysis.z_overrides.contains_key(id))
                .count();
            ui.label(if same {
                format!("有效 Z 修正：{first:.3} mm")
            } else {
                "有效 Z 修正：多个值".into()
            });
            ui.small(if count == 0 {
                format!("继承全局默认 {default:.3} mm")
            } else if count == units.len() {
                "来源：单元覆盖".into()
            } else {
                format!("来源：{count} 个覆盖，其余继承全局")
            });
            if ui
                .button(if units.len() == 1 {
                    "Z 修正…"
                } else {
                    "批量 Z 修正…"
                })
                .clicked()
            {
                self.begin(units, analysis, default);
            }
            ui.small("非负值，独立执行 Z += H；覆盖 0 与恢复继承不同。");
        });
    }
}

pub fn snapshot(state: &ViewerState) -> Snapshot {
    Snapshot {
        setup: state.analysis.setup(),
        fly: state.gcode_profile.fly,
    }
}

/// A geometry/scope change starts a new history; external configuration edits reset its baseline.
pub fn maintain(state: &mut ViewerState) {
    let epoch = (
        state.load_version,
        state.derived.inputs.geometry,
        state.derived.inputs.scope,
    );
    let current = snapshot(state);
    if state.cam_parameters.epoch != Some(epoch) {
        state.cam_parameters = Controls {
            epoch: Some(epoch),
            baseline: Some(current),
            ..Default::default()
        };
    } else if state.cam_parameters.baseline.as_ref() != Some(&current) {
        state.cam_parameters.undo.clear();
        state.cam_parameters.redo.clear();
        state.cam_parameters.baseline = Some(current);
    }
}

pub fn commit(state: &mut ViewerState, before: Snapshot, label: impl Into<String>) -> bool {
    let after = snapshot(state);
    if before == after {
        return false;
    }
    let label = label.into();
    state.cam_parameters.baseline = Some(after.clone());
    state.cam_parameters.undo.push(Change {
        before,
        after,
        label: label.clone(),
    });
    if state.cam_parameters.undo.len() > 100 {
        state.cam_parameters.undo.remove(0);
    }
    state.cam_parameters.redo.clear();
    state.derived.plan_changed();
    crate::rebuild_state_trajectory(state);
    crate::push_message(state, label);
    true
}

pub fn restore_default(state: &mut ViewerState, units: BTreeSet<UnitId>) {
    apply(state, Action::Set(units, None));
}

pub fn history(state: &mut ViewerState, redo: bool) {
    apply(state, if redo { Action::Redo } else { Action::Undo });
}

fn apply(state: &mut ViewerState, action: Action) {
    match action {
        Action::Set(units, height) => {
            if height.is_some_and(|h| !h.is_finite() || h < 0.0) {
                return;
            }
            let before = snapshot(state);
            let count = units.len();
            for id in units.into_iter().filter(|id| state.cam.unit(*id).is_some()) {
                if let Some(h) = height {
                    state.analysis.z_overrides.insert(id, h);
                } else {
                    state.analysis.z_overrides.remove(&id);
                }
            }
            let label = height.map_or_else(
                || format!("{count} 个单元恢复全局 Z 修正"),
                |h| format!("{count} 个单元 Z 修正设为 {h:.3} mm"),
            );
            commit(state, before, label);
        }
        Action::Undo | Action::Redo => {
            let redo = matches!(action, Action::Redo);
            let stack = if redo {
                &state.cam_parameters.redo
            } else {
                &state.cam_parameters.undo
            };
            let Some(change) = stack.last() else {
                return;
            };
            let target = if redo { &change.after } else { &change.before };
            let restored =
                CamAnalysis::restore_history(target.setup.clone(), &state.machining, &state.cam);
            match restored {
                Ok(analysis) => {
                    state.gcode_profile.fly = target.fly;
                    state.manual_tube = analysis.tube_section.clone().unwrap_or_default();
                    state.manual_pair = [None, None];
                    state.analysis = analysis;
                }
                Err(error) => {
                    crate::push_message(state, format!("CAM 历史无法恢复：{error}"));
                    return;
                }
            }
            let change = if redo {
                state.cam_parameters.redo.pop().unwrap()
            } else {
                state.cam_parameters.undo.pop().unwrap()
            };
            let label = format!("{}：{}", if redo { "重做" } else { "撤销" }, change.label);
            if redo {
                state.cam_parameters.undo.push(change);
            } else {
                state.cam_parameters.redo.push(change);
            }
            state.cam_parameters.baseline = Some(snapshot(state));
            state.derived.plan_changed();
            crate::rebuild_state_trajectory(state);
            crate::push_message(state, label);
        }
    }
}

pub fn ui(
    state: &mut ViewerState,
    selection: &mut SelectionState,
    ctx: &egui::Context,
    canvas: egui::Rect,
    camera: &Camera,
    transform: &GlobalTransform,
) -> Option<crate::cam_ui::Command> {
    if !state.derived.sources_current() {
        state.cam_parameters.context = None;
        state.cam_parameters.editor = None;
        return None;
    }
    let mut command = None;
    let mut action = None;
    let mut opened = false;
    if !state.cam_parameters.blocking()
        && !state.cam_workspace.menu_open
    {
        if let Some(pos) = ctx
            .input(|i| i.pointer.interact_pos())
            .filter(|p| canvas.contains(*p))
        {
            if ctx.input(|i| i.pointer.secondary_clicked()) && !ctx.egui_wants_pointer_input() {
                let hits =
                    crate::pick_cam_entities(state, camera, transform, Vec2::new(pos.x, pos.y));
                let hit = selection
                    .hovered()
                    .filter(|id| hits.contains(id))
                    .or_else(|| hits.first().copied())
                    .and_then(|id| state.cam.unit_for_entity(id));
                if let Some(id) = hit {
                    if !selection.cam_selected.contains(&id) {
                        selection.cam_selected = [id].into_iter().collect();
                    }
                    state.cam_parameters.context = Some((pos, selection.cam_selected.clone()));
                } else {
                    state.cam_parameters.context = Some((pos, BTreeSet::new()));
                }
                selection.drag_start = None;
                selection.drag_current = None;
                opened = true;
            }
        }
        if !ctx.egui_wants_keyboard_input() {
            ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Z)
                    || i.consume_key(egui::Modifiers::CTRL, egui::Key::Y)
                {
                    action = Some(Action::Redo);
                } else if i.consume_key(egui::Modifiers::CTRL, egui::Key::Z) {
                    action = Some(Action::Undo);
                }
            });
        }
    }
    if let Some((pos, units)) = state.cam_parameters.context.clone() {
        let response = egui::Area::new(egui::Id::new("cam_unit_context"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(canvas)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(200.0);
                    ui.label(format!("当前目标：{} 个加工单元", units.len()));
                    if ui
                        .add_enabled(!units.is_empty(), egui::Button::new("Z 修正…"))
                        .clicked()
                    {
                        state.cam_parameters.begin(
                            &units,
                            &state.analysis,
                            state.gcode_profile.machining_z_offset,
                        );
                    }
                    let overrides = units
                        .iter()
                        .any(|id| state.analysis.z_overrides.contains_key(id));
                    if ui
                        .add_enabled(overrides, egui::Button::new("恢复全局默认"))
                        .clicked()
                    {
                        action = Some(Action::Set(units.clone(), None));
                    }
                    ui.separator();
                    command = crate::cam_ui::context_actions(ui, state, &units);
                    ui.separator();
                    if ui
                        .add_enabled(
                            !state.cam_parameters.undo.is_empty(),
                            egui::Button::new("撤销 CAM 参数  Ctrl+Z"),
                        )
                        .clicked()
                    {
                        action = Some(Action::Undo);
                    }
                    if ui
                        .add_enabled(
                            !state.cam_parameters.redo.is_empty(),
                            egui::Button::new("重做 CAM 参数  Ctrl+Y"),
                        )
                        .clicked()
                    {
                        action = Some(Action::Redo);
                    }
                });
            });
        if action.is_some()
            || command.is_some()
            || !opened
                && (ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    || ctx.input(|i| {
                        i.pointer.any_click()
                            && i.pointer
                                .interact_pos()
                                .is_some_and(|p| !response.response.rect.contains(p))
                    }))
        {
            state.cam_parameters.context = None;
        }
    }
    if let Some(editor) = &mut state.cam_parameters.editor {
        let mut open = true;
        let mut close = false;
        egui::Window::new("加工单元 Z 修正")
            .id(egui::Id::new("cam_z_editor"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("将修改 {} 个加工单元", editor.units.len()));
                ui.label("绝对覆盖值（mm），不会与全局默认叠加");
                ui.add(
                    egui::DragValue::new(&mut editor.height)
                        .speed(0.1)
                        .range(0.0..=f64::INFINITY),
                );
                let valid = editor.height.is_finite() && editor.height >= 0.0;
                if !valid {
                    ui.colored_label(egui::Color32::LIGHT_RED, "请输入有限非负值");
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(valid, egui::Button::new("应用并重算"))
                        .clicked()
                    {
                        action = Some(Action::Set(editor.units.clone(), Some(editor.height)));
                        close = true;
                    }
                    if ui.button("恢复全局默认").clicked() {
                        action = Some(Action::Set(editor.units.clone(), None));
                        close = true;
                    }
                    close |= ui.button("取消").clicked();
                });
            });
        if close || !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.cam_parameters.editor = None;
        }
    }
    if let Some(editor) = &mut state.cam_parameters.end_editor {
        let (close, plane) = editor.ui(ctx);
        if let Some(plane) = plane {
            command = Some(crate::cam_ui::Command::Analysis(crate::CamAnalysisUiAction {
                logical_face: Some((editor.units.clone(), plane)), ..Default::default()
            }));
        }
        if close { state.cam_parameters.end_editor = None; }
    }
    if let Some(action) = action {
        apply(state, action);
    }
    command
}
