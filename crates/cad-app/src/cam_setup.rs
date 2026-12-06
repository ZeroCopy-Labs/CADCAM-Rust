//! Compact tube and finished-part setup. Actions use the shared CAM history/rebuild path.
use bevy_egui::egui;

use crate::{cam_analysis, CamAnalysisUiAction, ViewerState};

pub fn section(ui: &mut egui::Ui, state: &mut ViewerState) -> Option<CamAnalysisUiAction> {
    let mut action = CamAnalysisUiAction::default();
    ui.strong("方管截面");
    let mut tolerance = state.analysis.recognition_close_tolerance;
    ui.horizontal_wrapped(|ui| {
        ui.label("识别闭合容差");
        if ui.add(egui::DragValue::new(&mut tolerance).speed(0.001).max_decimals(4)
            .range(0.0..=f64::INFINITY).suffix(" mm").update_while_editing(false))
            .on_hover_text("按两端点的三维距离判断，默认 0.01 mm；0 关闭近闭合识别。仅影响截面/端面判定，保留原缺口和端点落刀。设置随项目保存，可撤销。")
            .changed()
        {
            action.recognition_close_tolerance = Some(tolerance);
        }
    });

    if let Some(current) = &state.analysis.tube_section {
        ui.label(format!(
            "当前 {:.3} × {:.3} · R {:.3}",
            current.size_y, current.size_z, current.radius
        ));
        ui.small(format!(
            "中心 Y {:.3} / Z {:.3} · {}",
            current.center_y,
            current.center_z,
            if current.source == cam_analysis::SectionSource::Auto {
                "自动识别"
            } else {
                "手动指定"
            }
        ));
        ui.horizontal_wrapped(|ui| {
            if ui.button("载入当前参数").clicked() {
                state.manual_tube = current.clone();
            }
            if ui
                .button("清除截面")
                .on_hover_text("清除后使用普通路径回退")
                .clicked()
            {
                action.clear_tube = true;
            }
        });
    } else {
        ui.weak("尚未指定截面，可选择候选或输入参数。");
        for (index, candidate) in state.analysis.tube_candidates.iter().enumerate() {
            ui.group(|ui| {
                ui.label(format!(
                    "{:.2} × {:.2} · R {:.2}",
                    candidate.size_y, candidate.size_z, candidate.radius
                ));
                ui.horizontal_wrapped(|ui| {
                    ui.small(format!(
                        "Y {:.2} / Z {:.2}",
                        candidate.center_y, candidate.center_z
                    ));
                    if ui.small_button("采用").clicked() {
                        action.apply_tube = Some(index);
                    }
                });
            });
        }
    }
    ui.separator();
    ui.label("手动参数");
    egui::Grid::new("cam_tube_draft")
        .num_columns(2)
        .show(ui, |ui| {
            for (label, value) in [
                ("中心 Y", &mut state.manual_tube.center_y),
                ("中心 Z", &mut state.manual_tube.center_z),
                ("宽度 Y", &mut state.manual_tube.size_y),
                ("高度 Z", &mut state.manual_tube.size_z),
                ("圆角 R", &mut state.manual_tube.radius),
            ] {
                ui.label(label);
                ui.add(egui::DragValue::new(value).speed(0.1));
                ui.end_row();
            }
        });
    let valid = crate::valid_tube_draft(&state.manual_tube);
    if !valid {
        ui.colored_label(
            egui::Color32::LIGHT_RED,
            "尺寸须为正数，圆角非负，参数须为有限值。",
        );
    }
    if ui
        .add_enabled(valid, egui::Button::new("应用手动截面"))
        .clicked()
    {
        action.manual_tube = Some(state.manual_tube.clone());
    }
    if action.clear_tube || action.apply_tube.is_some() || action.manual_tube.is_some() || action.recognition_close_tolerance.is_some() {
        Some(action)
    } else {
        None
    }
}

pub fn arrangements(ui: &mut egui::Ui, state: &mut ViewerState) -> Option<CamAnalysisUiAction> {
    let mut action = CamAnalysisUiAction::default();
    let analysis = &state.analysis;
    for issue in &analysis.pending_arrangements {
        ui.colored_label(egui::Color32::YELLOW, issue);
    }
    if !analysis.pending_arrangements.is_empty() && ui.button("已核对，采用当前安排").clicked()
    {
        action.acknowledge_pending = true;
    }
    for issue in &analysis.grouping_errors {
        ui.colored_label(egui::Color32::LIGHT_RED, issue);
    }
    if analysis.execution_order.is_empty() {
        ui.small("自动顺序沿 X 从左到右；成品段内先左端面，最后右端面。");
    } else {
        ui.small("按人工顺序逐单元加工，可在“取消人工设置”中恢复自动顺序。");
        if state.gcode_profile.fly.enabled || state.gcode_profile.fly.rectangular_enabled {
            ui.small("人工顺序生效期间暂停飞扫。");
        }
    }
    egui::CollapsingHeader::new("端面与成品段配对").id_salt("cam_part_boundaries").show(ui, |ui| {
        if analysis.tube_section.is_none() { ui.weak("未指定方管截面，当前使用普通单元排序。" ); }
        for (index, candidate) in analysis.machining_candidates.iter().enumerate() {
            if analysis.section_for_unit(candidate.unit_id).is_some() { continue; }
            ui.group(|ui| {
                ui.label(format!("候选 · X {:.2} … {:.2}", candidate.x_min, candidate.x_max))
                    .on_hover_text(format!("绕数 {} · 覆盖缺口 {} · 偏差 {:.3}", candidate.winding, candidate.coverage_gap_bins, candidate.maximum_deviation));
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("设为端面").clicked() { action.apply_machining = Some(index); }
                    if ui.small_button("定位").clicked() { action.locate_unit = Some(candidate.unit_id); }
                });
            });
        }
        if analysis.machining_sections.is_empty() {
            ui.weak("尚无端面，可选择单元后右键指定；断开片段可作为同一个端面。" );
        }
        for (index, section) in analysis.machining_sections.iter().enumerate() {
            ui.push_id(section.unit_id.0, |ui| {
                ui.label(format!("#{} · {}", index + 1, analysis.end_cut_side(section.unit_id).label()))
                    .on_hover_text(format!("X {:.3} … {:.3}\n绕数 {} · 成员 {} · 覆盖 {} 区位", section.x_min, section.x_max,
                        section.winding, section.boundary_units.len(), section.zone_mask.iter().filter(|covered| **covered).count()));
                ui.horizontal_wrapped(|ui| {
                    let mut trim = analysis.trim_sections.contains(&section.unit_id);
                    if ui.checkbox(&mut trim, "仅作修边").changed() { action.trim_section = Some((section.unit_id, trim)); }
                    if ui.small_button("定位").clicked() { action.locate_unit = Some(section.unit_id); }
                });
            });
        }
        if !analysis.machining_sections.is_empty() {
            ui.separator();
            for (side, selected) in state.manual_pair.iter_mut().enumerate() {
                let label = if side == 0 { "左端面" } else { "右端面" };
                let text = analysis.machining_sections.iter().position(|s| Some(s.unit_id) == *selected)
                    .map(|i| format!("#{}, {}", i + 1, label)).unwrap_or_else(|| format!("选择{label}"));
                egui::ComboBox::from_id_salt(("cam_part_pair", side)).selected_text(text).show_ui(ui, |ui| {
                    ui.selectable_value(selected, None, "请选择");
                    for (index, section) in analysis.machining_sections.iter().enumerate() {
                        if analysis.trim_sections.contains(&section.unit_id) { continue; }
                        ui.selectable_value(selected, Some(section.unit_id), format!("#{} · X {:.2} … {:.2}", index + 1, section.x_min, section.x_max));
                    }
                });
            }
            let valid_pair = matches!(state.manual_pair, [Some(left), Some(right)] if left != right)
                && state.manual_pair.iter().flatten().all(|id| analysis.machining_sections.iter().any(|s| s.unit_id == *id) && !analysis.trim_sections.contains(id));
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(valid_pair, egui::Button::new("应用配对")).clicked() {
                    if let [Some(left), Some(right)] = state.manual_pair { action.pair_sections = Some((left, right)); }
                }
                if ui.button("自动配对").clicked() { action.reset_pairs = true; }
            });
            ui.small("默认沿轴向两两配对；修边不参加成品段配对。" );
        }
    });
    if action.acknowledge_pending
        || action.pair_sections.is_some()
        || action.reset_pairs
        || action.trim_section.is_some()
        || action.apply_machining.is_some()
        || action.locate_unit.is_some()
    {
        Some(action)
    } else {
        None
    }
}
