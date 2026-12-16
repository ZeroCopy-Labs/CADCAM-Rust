//! Local activation UI shared by the locked screen and Help → Authorization.
use bevy_egui::egui;

use crate::{licensing, product_info::ProductInfo};

pub enum Action {
    SaveDrawing,
    SaveProject,
}

const PAGE_BG: egui::Color32 = egui::Color32::from_rgb(7, 11, 19);
const CARD_BG: egui::Color32 = egui::Color32::from_rgb(18, 25, 38);
const CARD_BORDER: egui::Color32 = egui::Color32::from_rgb(44, 61, 86);
const FIELD_BG: egui::Color32 = egui::Color32::from_rgb(9, 14, 23);
const FIELD_BORDER: egui::Color32 = egui::Color32::from_rgb(38, 55, 78);
const TEXT: egui::Color32 = egui::Color32::from_rgb(235, 242, 250);
const MUTED: egui::Color32 = egui::Color32::from_rgb(148, 166, 190);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(52, 130, 238);
const WARN: egui::Color32 = egui::Color32::from_rgb(242, 190, 94);
const ERROR: egui::Color32 = egui::Color32::from_rgb(245, 128, 128);
const SUCCESS: egui::Color32 = egui::Color32::from_rgb(120, 212, 170);

fn import_dialog(state: &mut licensing::State) {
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

fn license_location() -> Option<String> {
    let path = licensing::license_path().ok()?;
    let directory = path.parent()?;
    Some(format!("许可证文件检索位置：{}", directory.display()))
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
        Ok(code) => {
            ui.label("本机机器码");
            ui.add(egui::Label::new(egui::RichText::new(code).monospace()).wrap());
            if ui.button("复制机器码").clicked() {
                ui.ctx().copy_text(code.to_owned());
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
            import_dialog(state);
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
    if let Some(location) = license_location() {
        ui.small(location);
    }
}

pub fn locked(
    ctx: &egui::Context,
    product: &ProductInfo,
    icon: Option<&egui::TextureHandle>,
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
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(PAGE_BG)
                .inner_margin(egui::Margin::ZERO),
        )
        .show(&mut root, |ui| {
            let rect = ui.max_rect();
            let glow = (rect.width().min(rect.height()) * 0.65).max(180.0);
            ui.painter().circle_filled(
                rect.right_top() + egui::vec2(-rect.width() * 0.04, rect.height() * 0.10),
                glow,
                egui::Color32::from_rgba_unmultiplied(32, 91, 176, 28),
            );
            ui.painter().circle_filled(
                rect.left_bottom() + egui::vec2(rect.width() * 0.06, -rect.height() * 0.06),
                glow * 0.8,
                egui::Color32::from_rgba_unmultiplied(17, 112, 104, 22),
            );

            let card_width = (rect.width() - 48.0).clamp(300.0, 860.0);
            let max_card_height = (rect.height() - 32.0).max(240.0);
            let status = state.status();
            let machine = state.machine().map(str::to_owned).map_err(str::to_owned);
            let has_key = state.has_key();
            let license_id = state.license_id().map(str::to_owned);
            let expiry = state.expiry();

            egui::Area::new(egui::Id::new("activation_card"))
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                // Let the first layout pass see the full card height instead of the 400 pt default.
                .default_size(egui::vec2(card_width, max_card_height))
                .show(ctx, |ui| {
                    let mut style = ui.style().as_ref().clone();
                    style.text_styles.extend([
                        (egui::TextStyle::Small, egui::FontId::proportional(14.0)),
                        (egui::TextStyle::Body, egui::FontId::proportional(16.0)),
                        (egui::TextStyle::Button, egui::FontId::proportional(16.0)),
                        (egui::TextStyle::Heading, egui::FontId::proportional(28.0)),
                        (
                            egui::TextStyle::Monospace,
                            egui::FontId::new(15.0, egui::FontFamily::Monospace),
                        ),
                    ]);
                    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
                    style.spacing.button_padding = egui::vec2(18.0, 9.0);
                    ui.set_style(style);
                    ui.set_width(card_width);
                    egui::ScrollArea::vertical()
                        .id_salt("activation_scroll")
                        .max_height(max_card_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                                egui::Frame::new()
                                    .fill(CARD_BG)
                                    .stroke(egui::Stroke::new(1.0, CARD_BORDER))
                                    .corner_radius(egui::CornerRadius::same(20))
                                    .inner_margin(egui::Margin::same(36))
                                    .show(ui, |ui| {
                                        ui.set_min_width(card_width - 72.0);

                                        ui.horizontal(|ui| {
                                            if let Some(icon) = icon {
                                                ui.image((icon.id(), egui::vec2(52.0, 52.0)));
                                            }
                                            ui.vertical(|ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(product.name.as_str())
                                                            .size(30.0)
                                                            .strong()
                                                            .color(TEXT),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.label(
                                                    egui::RichText::new("软件授权与激活")
                                                        .size(15.0)
                                                        .color(MUTED),
                                                );
                                            });
                                        });
                                        ui.add_space(16.0);

                                        let warning =
                                            status.contains("尚未激活") || status.contains("到期");
                                        let tone = if warning { WARN } else { ERROR };
                                        let banner_bg = if warning {
                                            egui::Color32::from_rgb(38, 32, 23)
                                        } else {
                                            egui::Color32::from_rgb(39, 24, 29)
                                        };
                                        egui::Frame::new()
                                            .fill(banner_bg)
                                            .stroke(egui::Stroke::new(1.0, CARD_BORDER))
                                            .corner_radius(egui::CornerRadius::same(10))
                                            .inner_margin(egui::Margin::symmetric(16, 12))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    let (dot, _) = ui.allocate_exact_size(
                                                        egui::vec2(14.0, 24.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    ui.painter().circle_filled(dot.center(), 5.0, tone);
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(status.as_str())
                                                                .size(17.0)
                                                                .color(TEXT),
                                                        )
                                                        .wrap(),
                                                    );
                                                });
                                            });
                                        if license_id.is_some() || expiry.is_some() {
                                            ui.horizontal_wrapped(|ui| {
                                                if let Some(id) = &license_id {
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "许可证编号：{id}"
                                                        ))
                                                        .size(14.0)
                                                        .color(MUTED),
                                                    );
                                                }
                                                if let Some(expiry) = &expiry {
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "有效期：{expiry}"
                                                        ))
                                                        .size(14.0)
                                                        .color(MUTED),
                                                    );
                                                }
                                            });
                                        }
                                        ui.add_space(16.0);
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(
                                                    "复制本机机器码并发送给发行方，收到许可证文件后导入即可。",
                                                )
                                                .size(16.0)
                                                .color(TEXT),
                                            )
                                            .wrap(),
                                        );
                                        ui.add_space(4.0);

                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("本机机器码")
                                                    .size(15.0)
                                                    .strong()
                                                    .color(TEXT),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if let Ok(code) = &machine {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    egui::RichText::new("复制机器码")
                                                                        .size(15.0),
                                                                )
                                                                .corner_radius(
                                                                    egui::CornerRadius::same(8),
                                                                )
                                                                .min_size(egui::vec2(128.0, 36.0)),
                                                            )
                                                            .clicked()
                                                        {
                                                            ui.ctx().copy_text(code.clone());
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                        egui::Frame::new()
                                            .fill(FIELD_BG)
                                            .stroke(egui::Stroke::new(1.0, FIELD_BORDER))
                                            .corner_radius(egui::CornerRadius::same(10))
                                            .inner_margin(egui::Margin::symmetric(16, 13))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                match &machine {
                                                    Ok(code) => {
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(code.as_str())
                                                                    .font(egui::FontId::new(
                                                                        18.0,
                                                                        egui::FontFamily::Monospace,
                                                                    ))
                                                                    .color(TEXT),
                                                            )
                                                            .selectable(true)
                                                            .wrap(),
                                                        );
                                                    }
                                                    Err(error) => {
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(error.as_str())
                                                                    .size(15.0)
                                                                    .color(ERROR),
                                                            )
                                                            .wrap(),
                                                        );
                                                    }
                                                }
                                            });
                                        ui.add_space(12.0);

                                        let width = ui.available_width();
                                        let import_button = egui::Button::new(
                                            egui::RichText::new("导入许可证文件…")
                                                .size(17.0)
                                                .strong()
                                                .color(egui::Color32::WHITE),
                                        )
                                        .fill(if has_key {
                                            ACCENT
                                        } else {
                                            egui::Color32::from_rgb(43, 54, 71)
                                        })
                                        .corner_radius(egui::CornerRadius::same(10));
                                        if ui
                                            .add_enabled(
                                                has_key,
                                                import_button.min_size(egui::vec2(width, 46.0)),
                                            )
                                            .clicked()
                                        {
                                            import_dialog(state);
                                        }

                                        let message = state.message.trim().to_owned();
                                        if !message.is_empty() && message != status {
                                            let error = message.starts_with("导入失败");
                                            let (fill, color) = if error {
                                                (
                                                    egui::Color32::from_rgb(43, 24, 29),
                                                    ERROR,
                                                )
                                            } else {
                                                (
                                                    egui::Color32::from_rgb(22, 38, 34),
                                                    SUCCESS,
                                                )
                                            };
                                            ui.add_space(8.0);
                                            egui::Frame::new()
                                                .fill(fill)
                                                .stroke(egui::Stroke::new(1.0, CARD_BORDER))
                                                .corner_radius(egui::CornerRadius::same(10))
                                                .inner_margin(egui::Margin::symmetric(14, 10))
                                                .show(ui, |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(message.as_str())
                                                                .size(15.0)
                                                                .color(color),
                                                        )
                                                        .wrap(),
                                                    );
                                                });
                                        }

                                        if has_drawing {
                                            ui.add_space(14.0);
                                            ui.separator();
                                            ui.label(
                                                egui::RichText::new("当前工作尚未保存")
                                                    .size(16.0)
                                                    .strong()
                                                    .color(WARN),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(
                                                        "授权异常不会关闭当前图纸。建议先保存图纸或项目，再继续处理授权。",
                                                    )
                                                    .size(15.0)
                                                    .color(MUTED),
                                                )
                                                .wrap(),
                                            );
                                            ui.columns(2, |columns| {
                                                let width = columns[0].available_width();
                                                if columns[0]
                                                    .add_sized(
                                                        [width, 42.0],
                                                        egui::Button::new(
                                                            egui::RichText::new("保存当前图纸…")
                                                                .size(15.0),
                                                        )
                                                        .corner_radius(egui::CornerRadius::same(8)),
                                                    )
                                                    .clicked()
                                                {
                                                    action = Some(Action::SaveDrawing);
                                                }
                                                let width = columns[1].available_width();
                                                if columns[1]
                                                    .add_sized(
                                                        [width, 42.0],
                                                        egui::Button::new(
                                                            egui::RichText::new("保存当前项目…")
                                                                .size(15.0),
                                                        )
                                                        .corner_radius(egui::CornerRadius::same(8)),
                                                    )
                                                    .clicked()
                                                {
                                                    action = Some(Action::SaveProject);
                                                }
                                            });
                                        }

                                        ui.add_space(12.0);
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new("重新检查").size(15.0),
                                                    )
                                                    .corner_radius(egui::CornerRadius::same(8)),
                                                )
                                                .clicked()
                                            {
                                                state.reload();
                                                state.message = state.status();
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new("帮助  F1")
                                                                    .size(15.0)
                                                                    .color(MUTED),
                                                            )
                                                            .frame(false),
                                                        )
                                                        .clicked()
                                                    {
                                                        help = true;
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(2.0);
                                        if let Some(location) = license_location() {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(location)
                                                        .size(14.0)
                                                        .color(MUTED),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                        });
                });
        });
    (action, help)
}
