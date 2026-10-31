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
    if let Some(customer) = state.customer() {
        ui.label(format!("授权客户：{customer}"));
    }
    if let Some(id) = state.license_id() {
        ui.label(format!("许可证编号：{id}"));
    }
    if let Some(expiry) = state.expiry() {
        ui.label(format!("有效期：{expiry}"));
    }
    ui.separator();
    match state.machine() {
        Ok(machine) => {
            ui.label("本机机器码（仅包含标识摘要）");
            ui.add(egui::Label::new(egui::RichText::new(&machine.code).monospace()).wrap());
            if ui.button("复制机器码").clicked() {
                ui.ctx().copy_text(machine.code.clone());
            }
            ui.small(format!(
                "绑定方式：{}；更换机器后需重新签发。",
                machine.source
            ));
        }
        Err(error) => {
            ui.colored_label(egui::Color32::LIGHT_RED, error);
        }
    }
    let key_id = state.key_id();
    let has_key = key_id.is_some();
    if let Some(key) = key_id {
        ui.add(egui::Label::new(format!("签发公钥摘要：{key}")).wrap());
    }
    ui.add_space(8.0);
    ui.label("申请客户名称");
    ui.add(
        egui::TextEdit::singleline(&mut state.request_customer)
            .char_limit(200)
            .desired_width(f32::INFINITY),
    );
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                has_key && state.machine().is_ok(),
                egui::Button::new("导出授权申请…"),
            )
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("导出本机授权申请")
                .add_filter("授权申请", &["cadcam-request"])
                .set_file_name("machine.cadcam-request")
                .save_file()
            {
                state.message = match state.export_request(&path) {
                    Ok(()) => format!("已导出申请：{}。请发送给发行人签发。", path.display()),
                    Err(error) => error,
                };
            }
        }
        if ui
            .add_enabled(has_key, egui::Button::new("导入许可证…"))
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
    ui.small("申请文件不会包含原始硬件序列号；本流程不自动联网。许可证保存在：");
    ui.add(egui::Label::new(licensing::license_path().display().to_string()).wrap());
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
            crate::app_ui::logo(ui, 32.0);
            ui.heading(&product.name);
            help = ui.button("帮助  F1").clicked();
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.set_max_width(760.0);
            ui.label("导出本机申请 → 联系发行人 → 导入许可证。激活后可继续使用 CAD/CAM。");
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
