//! A wireframe tool direction marker whose origin is the machining point.
use bevy::prelude::*;

use crate::{cam_view::workpiece, SpaceMode, SpaceState, ToolheadGizmos, ViewerState};

/// Draw the cone with gizmos. This avoids compiling the PBR mesh pipeline for
/// a single translucent marker; the first pipeline load is the slowest part of
/// startup on low-end integrated GPUs.
pub fn update(state: Res<ViewerState>, space: Res<SpaceState>, mut gizmos: Gizmos<ToolheadGizmos>) {
    if !state.license.allowed()
        || space.mode != SpaceMode::Cam
        || !state.derived.trajectory_current()
        || !state.cam_workspace.display.tool_direction
    {
        return;
    }
    let Some(pose) = state.trajectory_view.current_pose() else {
        return;
    };
    let center = state
        .analysis
        .tube_section
        .as_ref()
        .map(|s| [s.center_y, s.center_z]);
    let frame = state.view;
    let tip = frame.point(workpiece([pose.x, pose.y, pose.z], pose.a, center));
    let height = (frame.pixel_size * 48.0) as f32;
    // Local +Y points toward the cone tip; the base stays behind the machining point.
    let (sin, cos) = if center.is_some() {
        pose.a.to_radians().sin_cos()
    } else {
        (0.0, 1.0)
    };
    let forward = Vec3::new(0.0, -cos as f32, sin as f32);
    if !tip.is_finite() || !height.is_finite() || height <= 0.0 {
        return;
    }

    let radius = height * 0.24;
    let base = tip - forward * height;
    let side = if forward.dot(Vec3::Y).abs() > 0.95 {
        Vec3::X
    } else {
        forward.cross(Vec3::Y).normalize()
    };
    let other = forward.cross(side).normalize();
    let color = Color::srgba(1.0, 0.28, 0.16, 0.85);
    const SEGMENTS: usize = 24;
    let mut previous = base + side * radius;
    for index in 1..=SEGMENTS {
        let angle = index as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let next = base + radius * (side * angle.cos() + other * angle.sin());
        gizmos.line(previous, next, color);
        if index % 2 == 0 {
            gizmos.line(tip, next, color);
        }
        previous = next;
    }
}
