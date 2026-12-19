//! Shared dark visual language for the application's egui surfaces.
use bevy_egui::egui::{
    self, Color32, CornerRadius, FontId, Margin, Shadow, Stroke, TextStyle,
};

pub const PANEL: Color32 = Color32::from_rgb(14, 21, 33);
pub const SURFACE: Color32 = Color32::from_rgb(18, 26, 40);
pub const FIELD: Color32 = Color32::from_rgb(9, 14, 23);
pub const BORDER: Color32 = Color32::from_rgb(44, 61, 86);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(34, 49, 70);
pub const TEXT: Color32 = Color32::from_rgb(235, 242, 250);
pub const MUTED: Color32 = Color32::from_rgb(148, 166, 190);
pub const ACCENT: Color32 = Color32::from_rgb(52, 130, 238);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(84, 159, 255);
pub const WARNING: Color32 = Color32::from_rgb(242, 190, 94);
pub const ERROR: Color32 = Color32::from_rgb(245, 128, 128);

pub fn apply(context: &egui::Context) {
    context.style_mut_of(egui::Theme::Dark, |style| {
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(11.5));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(20.0));
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(13.5, egui::FontFamily::Monospace),
        );

        style.spacing.item_spacing = egui::vec2(8.0, 5.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.interact_size = egui::vec2(40.0, 24.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.menu_margin = Margin::symmetric(8, 6);

        let visuals = &mut style.visuals;
        visuals.dark_mode = true;
        visuals.weak_text_alpha = 0.7;
        visuals.panel_fill = PANEL;
        visuals.window_fill = SURFACE;
        visuals.window_stroke = Stroke::new(1.0, BORDER);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.window_shadow = Shadow {
            offset: [0, 12],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(120),
        };
        visuals.menu_corner_radius = CornerRadius::same(8);
        visuals.popup_shadow = Shadow {
            offset: [0, 8],
            blur: 22,
            spread: 0,
            color: Color32::from_black_alpha(110),
        };
        visuals.faint_bg_color = Color32::from_rgb(23, 34, 50);
        visuals.extreme_bg_color = FIELD;
        visuals.text_edit_bg_color = Some(FIELD);
        visuals.code_bg_color = Color32::from_rgb(12, 18, 29);
        visuals.hyperlink_color = ACCENT_HOVER;
        visuals.warn_fg_color = WARNING;
        visuals.error_fg_color = ERROR;
        visuals.selection.bg_fill = Color32::from_rgb(31, 80, 140);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);

        visuals.widgets.noninteractive.bg_fill = PANEL;
        visuals.widgets.noninteractive.weak_bg_fill = PANEL;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SOFT);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

        visuals.widgets.inactive.bg_fill = FIELD;
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(24, 35, 52);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SOFT);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

        visuals.widgets.hovered.bg_fill = Color32::from_rgb(28, 43, 65);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(32, 50, 75);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(71, 102, 143));
        visuals.widgets.hovered.fg_stroke =
            Stroke::new(1.5, Color32::from_rgb(245, 249, 255));
        visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

        visuals.widgets.active.bg_fill = Color32::from_rgb(33, 52, 79);
        visuals.widgets.active.weak_bg_fill = Color32::from_rgb(36, 59, 90);
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, Color32::from_rgb(93, 133, 182));
        visuals.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        visuals.widgets.active.corner_radius = CornerRadius::same(6);

        visuals.widgets.open.bg_fill = Color32::from_rgb(24, 38, 58);
        visuals.widgets.open.weak_bg_fill = Color32::from_rgb(24, 38, 58);
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
        visuals.widgets.open.corner_radius = CornerRadius::same(6);
    });
}
