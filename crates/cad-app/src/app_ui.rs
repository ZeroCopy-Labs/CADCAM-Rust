//! Embedded product identity and offline help. The modal preserves active command drafts.
use bevy::prelude::*;
use bevy_egui::egui;

use crate::branding::Branding;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub struct Controls {
    pub open: bool,
    tab: usize,
    icon_loaded: bool,
    product_icon: Option<egui::TextureHandle>,
    release_open: bool,
}

impl Controls {
    fn prepare(&mut self, ctx: &egui::Context) {
        if !self.icon_loaded {
            if let Ok(icon) = image::load_from_memory_with_format(
                include_bytes!("../../../resource/G.ico"),
                image::ImageFormat::Ico,
            ) {
                let icon = icon.to_rgba8();
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width() as usize, icon.height() as usize],
                    icon.as_raw(),
                );
                self.product_icon = Some(ctx.load_texture("product_icon", color, egui::TextureOptions::LINEAR));
            }
            self.icon_loaded = true;
        }
    }

    pub fn icon(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        self.prepare(ctx);
        self.product_icon.clone()
    }

    pub fn menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("帮助", |ui| {
            for (tab, title) in [
                "快速入门  F1",
                "CAD 操作",
                "CAM 操作",
                "关于与授权",
            ]
            .iter()
            .enumerate()
            {
                if ui.button(*title).clicked() {
                    self.tab = tab;
                    self.open = true;
                    ui.close();
                }
            }
        });
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        branding: &mut Branding,
        license: &mut crate::licensing::State,
    ) {
        if !self.open {
            return;
        }
        self.prepare(ctx);
        let viewport = ctx.viewport_rect();
        let size = (viewport.size() - egui::vec2(48.0, 48.0))
            .max(egui::vec2(160.0, 180.0))
            .min(egui::vec2(780.0, 620.0));
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("application_help"));
        let area = modal.area.clone().constrain_to(viewport).default_size(size);
        let response = modal.area(area).show(ctx, |ui| {
            ui.set_min_size(size);
            ui.set_max_size(size);
            ui.horizontal(|ui| {
                if let Some(icon) = &self.product_icon {
                    ui.image((icon.id(), egui::vec2(40.0, 40.0)));
                }
                ui.vertical(|ui| {
                    ui.heading(&branding.info.name);
                    ui.label(format!("帮助 · 版本 {VERSION}"));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button("关闭").clicked();
                });
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for (index, title) in ["快速入门", "CAD 操作", "CAM 操作", "关于与授权"]
                    .iter()
                    .enumerate()
                {
                    ui.selectable_value(&mut self.tab, index, *title);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("help_content")
                .auto_shrink([false, false])
                .max_height(ui.available_height())
                .show(ui, |ui| match self.tab {
                    0 => quick_start(ui),
                    1 => cad_help(ui),
                    2 => cam_help(ui),
                    _ => {
                        about(ui, branding, &mut self.release_open);
                        ui.separator();
                        crate::license_ui::details(ui, license);
                    }
                });
        });
        if close || response.should_close() {
            self.open = false;
        }
    }
}

fn quick_start(ui: &mut egui::Ui) {
    ui.heading("从图纸到 G 代码");
    for (title, text) in [
        ("1  打开或新建", "文件菜单打开 DXF/DWG 或 .cadcam 项目，也可将 DXF/DWG 文件拖入窗口；Ctrl+N 新建图纸。"),
        ("2  CAD 编辑", "使用默认功能区绘图、修改及设置图层。选择后可点击夹点，拾取新位置再点击确认，也可输入坐标。"),
        ("3  CAM 规划", "切换到 CAM，检查管材截面、左右断面、加工单元及顺序。一个成品段按左端面、各区位、右端面加工。"),
        ("4  设置工艺", "打开顶部“G代码配置”，设置程序头尾、安全高度、旋转策略、修正及飞扫。文件级可设置全局速度和 A 轴速度比例，文件头中的 F 优先。"),
        ("5  检查刀路", "在 CAM 显示列表选择轮廓、路径、箭头和编号，使用 G-code 侧栏与底部定位条逐行查看。"),
        ("6  保存与导出", "保存 DXF 保留图纸；保存 .cadcam 项目保留加工安排。通过“导出 G 代码”或“校验并导出”输出 NC 文件。"),
    ] {
        ui.add_space(8.0);
        ui.strong(title);
        ui.label(text);
    }
}

fn cad_help(ui: &mut egui::Ui) {
    ui.heading("视角与选择");
    for text in [
        "中键拖动平移，Shift + 中键旋转，滚轮缩放；右上角视角魔方切换常用视图。",
        "单击选中图元，继续选择可追加，Shift 移除；框选方向区分完全包含与交叉选择。Tab 切换重叠候选。",
        "选中后点击夹点激活，移动鼠标或输入参数，第二次点击确认。直线中间夹点用于移动整条直线。Esc 取消当前操作。",
    ] {
        ui.label(text);
        ui.add_space(6.0);
    }
    ui.heading("命令、输入与快捷键");
    ui.label("光标旁动态输入与底部命令行共享操作；底部显示当前步骤提示。Enter / Space 确认或重复命令，Tab 切换动态字段。坐标支持绝对值、@相对值和 @长度<角度。注意当前工作平面。" );
    egui::Grid::new("help_shortcuts")
        .striped(true)
        .show(ui, |ui| {
            for (key, text) in [
                ("Ctrl+O / Ctrl+S", "打开 / 保存"),
                ("Ctrl+Z / Ctrl+Y", "撤销 / 重做"),
                ("Delete", "删除所选图元"),
                ("F3 / F9", "对象捕捉 / 栅格捕捉"),
                ("F7 / F8 / F10", "栅格显示 / 正交 / 极轴"),
                ("F12", "动态输入"),
                ("F1", "打开帮助"),
            ] {
                ui.monospace(key);
                ui.label(text);
                ui.end_row();
            }
        });
    ui.add_space(6.0);
    ui.label("底部状态栏可调整捕捉与栅格，实时坐标可切换 WCS 与工作平面坐标。绘图和修改命令请按底部提示完成每一步。" );
}

fn cam_help(ui: &mut egui::Ui) {
    ui.heading("选择与安排");
    ui.label("截面页的识别闭合容差默认 0.01 mm，仅影响截面/端面识别；开放路径仍从真实端点落刀并保留缺口。执行按 X 从左到右，成品段整体加工，组外单元按位置插入。" );

    ui.label(
        "左侧可切换截面、加工安排、加工树；安排按成品段统一显示左右端面和加工顺序。加工树、画布和属性面板共享选择，加工树双击或“定位”查看单元；画布双击反转加工方向，拖动红色箭头设置起点，右键支持批量调整。",
    );
    ui.add_space(8.0);
    ui.heading("修正与飞扫");
    ui.label("闭合轮廓沿线选起点，开放链在两个端点间选择；拖动时松开应用，Esc 取消。顶部“取消人工设置”可按类/全部恢复自动，右键可只恢复所选，支持撤销。多个断开片段可右键“作为同一个端面”，参考面不补切缺口。" );

    ui.label("Z 修正为非负值，在生成的加工 Z 坐标上加 H；单元可覆盖全局值或恢复继承。端面壁厚补偿按左右端面方向修正 X。" );
    ui.label("通用飞扫按同区位孔列往返加工轮廓两侧；纯矩形飞扫采用去程、返程及蛇形三个阶段。带人工方向、起点或顺序的组使用普通加工。飞扫批内关光连接，矩形批内及阶段之间不抬刀，请按实际工件评估。" );
    ui.add_space(8.0);
    ui.heading("显示与逐行查看");
    ui.label("CAM 显示列表独立控制原图、修正单元、路径、箭头和编号。蓝色路径为空移，橙色为切削，紫色为飞扫关光连接，黄色突出当前行；线框圆锥尖端指向已知加工点。" );
    ui.label("点击 G-code 行或拖动底部定位条查看刀头位置。Shift + 拖动可逐行细调，定位条获焦后支持 Shift + 滚轮或左右键。播放为逐行演示，不代表实际加工时间。未能解释的自定义指令不会推测刀头姿态。" );
    ui.add_space(8.0);
    ui.heading("输出前检查");
    ui.label("修改图纸或工艺后等待重算完成。程序提供基础校验，输出仍需结合数控系统、激光启停指令及实际机床检查。" );
}

fn about(ui: &mut egui::Ui, branding: &mut Branding, release_open: &mut bool) {
    let product = &branding.info;
    ui.heading(&product.name);
    let version = ui
        .add(egui::Label::new(format!("版本 {VERSION} · Windows x64")).sense(egui::Sense::click()));
    if version.clicked() && ui.input(|i| i.modifiers.ctrl && i.modifiers.shift) {
        *release_open = !*release_open;
    }
    if !product.description.trim().is_empty() {
        ui.label(&product.description);
    }
    ui.add_space(10.0);
    for (label, value) in [
        ("发行方", &product.publisher),
        ("技术支持", &product.contact),
        ("网站", &product.website),
    ] {
        if !value.trim().is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("{label}："));
                ui.label(value);
            });
        }
    }
    if !product.notes.trim().is_empty() {
        ui.separator();
        ui.label(&product.notes);
    }
    ui.add_space(12.0);
    if ui.button("复制软件信息").clicked() {
        ui.ctx().copy_text(format!(
            "{} {VERSION}\n发行方：{}\n技术支持：{}\n网站：{}\n{}\n{}",
            product.name,
            product.publisher,
            product.contact,
            product.website,
            product.description,
            product.notes
        ));
    }
    if *release_open {
        ui.separator();
        ui.strong("发行配置");
        ui.add(egui::Label::new(format!("当前来源：{}", branding.source)).wrap());
        ui.label("从发行工具生成签名资料后导入；该入口不改变产品标识和授权。");
        if ui.button("导入签名发行资料…").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("导入签名发行资料")
                .add_filter("签名发行资料", &["cadcam-branding"])
                .pick_file()
            {
                if let Err(error) = branding.import(&path) {
                    branding.message = format!("导入失败：{error}");
                }
            }
        }
        if !branding.message.is_empty() {
            ui.add(egui::Label::new(&branding.message).wrap());
        }
    }
}

#[cfg(windows)]
pub fn configure_window(
    window: Single<Entity, With<bevy::window::PrimaryWindow>>,
    mut installed: Local<bool>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    use winit::platform::windows::IconExtWindows;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if *installed {
        return;
    }
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        if let Some(window) = windows.get_window(*window) {
            match winit::window::Icon::from_resource(1, None) {
                Ok(icon) => window.set_window_icon(Some(icon)),
                Err(error) => warn!("无法加载内嵌窗口图标：{error}"),
            }
            if let Ok(handle) = window.window_handle() {
                if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                    use windows_sys::Win32::Graphics::Dwm::{
                        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR,
                        DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
                        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
                    };
                    let hwnd = handle.hwnd.get() as *mut core::ffi::c_void;
                    // COLORREF values mirror the egui palette for a readable dark frame.
                    let caption_color = 0x0021_150E_u32;
                    let text_color = 0x00FA_F2EB_u32;
                    let border_color = 0x0056_3D2C_u32;
                    let round = DWMWCP_ROUND;
                    // Only force the custom frame on Windows 11+, where the caption and
                    // text colors below are supported; older systems keep the native frame.
                    // SAFETY: the primary window owns this HWND on the main thread.
                    let caption_supported = unsafe {
                        DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_CAPTION_COLOR as u32,
                            &caption_color as *const _ as *const _,
                            std::mem::size_of_val(&caption_color) as u32,
                        )
                    } >= 0;
                    if caption_supported {
                        let dark = 1_i32;
                        unsafe {
                            DwmSetWindowAttribute(
                                hwnd,
                                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                                &dark as *const _ as *const _,
                                std::mem::size_of_val(&dark) as u32,
                            );
                            DwmSetWindowAttribute(
                                hwnd,
                                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                                &round as *const _ as *const _,
                                std::mem::size_of_val(&round) as u32,
                            );
                            DwmSetWindowAttribute(
                                hwnd,
                                DWMWA_CAPTION_COLOR as u32,
                                &caption_color as *const _ as *const _,
                                std::mem::size_of_val(&caption_color) as u32,
                            );
                            DwmSetWindowAttribute(
                                hwnd,
                                DWMWA_TEXT_COLOR as u32,
                                &text_color as *const _ as *const _,
                                std::mem::size_of_val(&text_color) as u32,
                            );
                            DwmSetWindowAttribute(
                                hwnd,
                                DWMWA_BORDER_COLOR as u32,
                                &border_color as *const _ as *const _,
                                std::mem::size_of_val(&border_color) as u32,
                            );
                        }
                    }
                }
            }
            *installed = true;
        }
    });
}

#[cfg(not(windows))]
pub fn configure_window() {}
