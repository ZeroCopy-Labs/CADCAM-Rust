//! Local activation UI shared by the locked screen and Help → Authorization.
use bevy_egui::egui;

use crate::{licensing, product_info::ProductInfo};

pub enum Action {
    SaveDrawing,
    SaveProject,
}

pub fn details(ui: &mut egui::Ui, state: &mut licensing::State) {
    ui.heading("软件授权");
    ui.label(state.status());
    if let Some(id) = state.license_id() {
        ui.label(format!("许可证编号：{id}"));
    }
    if let Some(expiry) = state.expiry() {
        ui.label(format!("有效期：{expiry}"));
    }
    ui.separator();
    match state.machine() {
        Ok(machine) => {
            ui.label("本机机器码");
            ui.add(egui::Label::new(egui::RichText::new(&machine.code).monospace()).wrap());
            if ui.button("复制机器码").clicked() {
                ui.ctx().copy_text(machine.code.clone());
            }
        }
        Err(error) => {
            ui.colored_label(egui::Color32::LIGHT_RED, error);
        }
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(state.has_key(), egui::Button::new("导入许可证…"))
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("导入本机许可证")
                .add_filter("许可证", &["cadcam-license"])
                .pick_file()
            {
                state.message = match state.import(&path) {
                    Ok(()) => "许可证验证并保存成功，授权已生效。".into(),
                    Err(error) => format!("导入失败，原授权保留：{error}"),
                };
            }
        }
        if ui.button("重新检查").clicked() {
            state.reload();
            state.message = state.status();
        }
    });
    if !state.message.is_empty() {
        ui.add(egui::Label::new(&state.message).wrap());
    }
    ui.add_space(8.0);
    if let Ok(path) = licensing::license_path() {
        ui.small(format!("许可证位置：{}", path.display()));
    }
}

pub fn locked(
    ctx: &egui::Context,
    product: &ProductInfo,
    state: &mut licensing::State,
    has_drawing: bool,
) -> (Option<Action>, bool) {
    let mut action = None;
    let mut help = false;
    let mut root = egui::Ui::new(
        ctx.clone(),
        egui::Id::new("activation_root"),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::CentralPanel::default().show(&mut root, |ui| {
        ui.horizontal(|ui| {
            ui.heading(&product.name);
            help = ui.button("帮助  F1").clicked();
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.set_max_width(760.0);
            ui.label("复制机器码发给发行方，收到许可证后导入。");
            ui.add_space(12.0);
            details(ui, state);
            if has_drawing {
                ui.separator();
                ui.label("授权状态已变化，当前图纸仍保留，可先保存工作。");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("保存当前图纸…").clicked() {
                        action = Some(Action::SaveDrawing);
                    }
                    if ui.button("保存当前项目…").clicked() {
                        action = Some(Action::SaveProject);
                    }
                });
            }
        });
    });
    (action, help)
}
