//! A translucent tool direction marker whose mesh origin is the machining point.
use bevy::{
    mesh::{ConeAnchor, ConeMeshBuilder},
    prelude::*,
};

use crate::{cam_view::workpiece, SpaceMode, SpaceState, ViewerState};

#[derive(Component)]
pub struct Toolhead;

pub fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Toolhead,
        Mesh3d(meshes.add(ConeMeshBuilder::new(0.24, 1.0, 32).anchor(ConeAnchor::Tip))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.28, 0.16, 0.28),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        Visibility::Hidden,
    ));
}

pub fn update(
    state: Res<ViewerState>,
    space: Res<SpaceState>,
    marker: Single<(&mut Transform, &mut Visibility), With<Toolhead>>,
) {
    let (mut transform, mut visibility) = marker.into_inner();
    *visibility = Visibility::Hidden;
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
    *transform = Transform {
        translation: tip,
        rotation: Quat::from_rotation_arc(Vec3::Y, forward),
        scale: Vec3::splat(height),
    };
    *visibility = Visibility::Inherited;
}
