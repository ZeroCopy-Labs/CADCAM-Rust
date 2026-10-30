//! Physical-line seeking: absolute coarse positioning and fixed-pixel fine adjustment.
use bevy_egui::egui;

#[derive(Default)]
pub struct Timeline {
    drag: Option<Drag>,
    wheel: f32,
}

struct Drag {
    x: f32,
    fine: bool,
    fraction: f64,
    offset: f64,
}

impl Timeline {
    pub fn ui(&mut self, ui: &mut egui::Ui, current: usize, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 28.0),
            egui::Sense::click_and_drag(),
        );
        let rail = rect.shrink2(egui::vec2(8.0, 8.0));
        if !ui.is_enabled() {
            self.drag = None;
            self.wheel = 0.0;
            ui.painter()
                .rect_filled(rail, 4.0, ui.visuals().extreme_bg_color);
            return None;
        }
        let shift = ui.input(|i| i.modifiers.shift);
        let mut target = current.min(last);
        let mut seek = false;
        if response.clicked()
            || (response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()))
        {
            response.request_focus();
            if let Some(pointer) = response.interact_pointer_pos() {
                let absolute =
                    ((pointer.x - rail.left()) / rail.width().max(1.0)) as f64 * last as f64;
                let drag = self.drag.get_or_insert(Drag {
                    x: pointer.x,
                    fine: shift,
                    fraction: 0.0,
                    offset: 0.0,
                });
                if drag.fine != shift {
                    drag.x = pointer.x;
                    drag.fine = shift;
                    drag.fraction = 0.0;
                    drag.offset = target as f64 - absolute;
                }
                if shift {
                    // Six logical pixels always mean one line, regardless of program size.
                    drag.fraction += (pointer.x - drag.x) as f64 / 6.0;
                    let steps = drag.fraction.trunc() as isize;
                    drag.fraction -= steps as f64;
                    target = target.saturating_add_signed(steps).min(last);
                } else {
                    target = (absolute + drag.offset).round().clamp(0.0, last as f64) as usize;
                }
                drag.x = pointer.x;
                seek = true;
            }
        } else {
            self.drag = None;
        }
        if response.has_focus() {
            let steps = ui.input_mut(|i| {
                let modifiers = if shift {
                    egui::Modifiers::SHIFT
                } else {
                    egui::Modifiers::NONE
                };
                let next = i.consume_key(modifiers, egui::Key::ArrowRight) as isize;
                let previous = i.consume_key(modifiers, egui::Key::ArrowLeft) as isize;
                if next != 0 || previous != 0 {
                    seek = true;
                }
                if i.consume_key(modifiers, egui::Key::Home) {
                    target = 0;
                    seek = true;
                }
                if i.consume_key(modifiers, egui::Key::End) {
                    target = last;
                    seek = true;
                }
                let mut wheel = 0.0;
                if shift {
                    i.events.retain(|event| {
                        if let egui::Event::MouseWheel { unit, delta, .. } = event {
                            wheel -= match unit {
                                egui::MouseWheelUnit::Point => (delta.y + delta.x) / 40.0,
                                _ => delta.y + delta.x,
                            };
                            seek = true;
                            false
                        } else {
                            true
                        }
                    });
                    if wheel != 0.0 {
                        i.smooth_scroll_delta = egui::Vec2::ZERO;
                    }
                }
                self.wheel += wheel;
                let wheel_steps = self.wheel.trunc() as isize;
                self.wheel -= wheel_steps as f32;
                next - previous + wheel_steps
            });
            target = target.saturating_add_signed(steps).min(last);
        } else {
            self.wheel = 0.0;
        }
        let fraction = if last == 0 {
            0.0
        } else {
            target as f32 / last as f32
        };
        let x = egui::lerp(rail.x_range(), fraction);
        let color = if response.has_focus() {
            ui.visuals().selection.bg_fill
        } else {
            egui::Color32::from_rgb(65, 155, 230)
        };
        ui.painter()
            .rect_filled(rail, 4.0, ui.visuals().extreme_bg_color);
        ui.painter().rect_filled(
            egui::Rect::from_min_max(rail.min, egui::pos2(x, rail.bottom())),
            4.0,
            color,
        );
        ui.painter()
            .circle_filled(egui::pos2(x, rail.center().y), 7.0, color);
        response.on_hover_text("拖动定位整个程序；Shift + 拖动：每 6 逻辑像素一行。点击后可用左右键、Shift + 滚轮逐行微调，Home/End 跳转首尾。");
        seek.then_some(target)
    }
}
