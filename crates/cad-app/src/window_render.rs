//! Keep the editor alive across Windows minimize/restore and DX12 surface resizes.
use bevy::{
    prelude::*,
    render::{
        camera::ExtractedCamera,
        error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy},
        render_resource::SpecializedRenderPipelines,
        renderer::RenderAdapterInfo,
        settings::Backends,
        view::{
            cleanup_view_targets_for_resize,
            window::{create_surfaces, ExtractedWindow, SurfaceData},
            ViewTarget, ViewTargetAttachments,
        },
        Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems,
    },
    window::{PrimaryWindow, RequestRedraw},
    winit::{UpdateMode, WinitSettings},
};
use bevy_egui::{render::EguiPipeline, PrimaryEguiContext};
use std::time::Duration;

use crate::{graphics_backend, startup_log::record, MainCamera, ViewerState};

pub struct WindowRenderPlugin;

#[derive(Resource, Default)]
pub struct WindowState {
    previous_settings: Option<WinitSettings>,
    // Errors are delivered on the following extraction, possibly after restore.
    restore_frames: u8,
    attempts: u8,
    fatal: bool,
}

#[derive(Resource, Default)]
struct SurfaceState {
    suspended: bool,
    last_size: Option<UVec2>,
    retry: bool,
}

impl Plugin for WindowRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WindowState>()
            .insert_resource(RenderErrorHandler(render_error))
            .add_systems(First, track_window);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .init_resource::<SurfaceState>()
                .add_systems(RenderStartup, reset_egui_on_recovery)
                .add_systems(ExtractSchedule, extract_window_state)
                .add_systems(
                    Render,
                    prepare_surface
                        .in_set(RenderSystems::PrepareViews)
                        .before(cleanup_view_targets_for_resize)
                        .before(create_surfaces),
                );
        }
    }
}

pub fn visible(state: Res<WindowState>) -> bool {
    state.previous_settings.is_none() && !state.fatal
}

fn track_window(
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut cameras: Query<&mut Camera, Or<(With<MainCamera>, With<PrimaryEguiContext>)>>,
    mut state: ResMut<WindowState>,
    mut settings: ResMut<WinitSettings>,
    mut viewer: ResMut<ViewerState>,
    mut redraw: MessageWriter<RequestRedraw>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    let (entity, window) = *window;
    let minimized = window.physical_width() == 0
        || window.physical_height() == 0
        || bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
            windows.get_window(entity).and_then(|w| w.is_minimized()) == Some(true)
        });
    if minimized == state.previous_settings.is_some() {
        if !minimized && state.restore_frames > 0 {
            state.restore_frames -= 1;
            if state.restore_frames == 0 {
                state.attempts = 0;
            }
        }
        return;
    }
    for mut camera in &mut cameras {
        camera.is_active = !minimized;
    }
    if minimized {
        viewer.trajectory_view.pause();
        state.previous_settings = Some(settings.clone());
        let idle = UpdateMode::reactive_low_power(Duration::from_millis(250));
        settings.focused_mode = idle;
        settings.unfocused_mode = idle;
        record("window: minimized, canvas suspended");
    } else if let Some(previous) = state.previous_settings.take() {
        *settings = previous;
        state.restore_frames = 3;
        redraw.write(RequestRedraw);
        record("window: restored, redraw requested");
    }
}

fn extract_window_state(state: Extract<Res<WindowState>>, mut surface: ResMut<SurfaceState>) {
    surface.suspended = state.previous_settings.is_some();
}

fn prepare_surface(
    mut commands: Commands,
    mut surface: ResMut<SurfaceState>,
    mut windows: Query<(Entity, &mut ExtractedWindow), With<PrimaryWindow>>,
    orphaned: Query<Entity, (With<ViewTarget>, Without<ExtractedCamera>)>,
) {
    // Bevy 0.20's resize cleanup only visits entities still carrying ExtractedCamera.
    // On a zero-sized window that component is already gone, but its DX12 view survives.
    for entity in &orphaned {
        commands.entity(entity).remove::<ViewTarget>();
    }
    for (entity, mut window) in &mut windows {
        if surface.suspended {
            // Keep the existing SurfaceData. Extraction recreates the window component
            // on restore, so no 1x1 swap chain or texture acquisition is needed here.
            commands.entity(entity).remove::<ExtractedWindow>();
            continue;
        }
        let size = UVec2::new(window.physical_width, window.physical_height);
        if surface.retry || surface.last_size.is_some_and(|last| last != size) {
            window.size_changed = true;
        }
        surface.retry = false;
        surface.last_size = Some(size);
    }
}

// bevy_egui initializes its GPU buffers and cached pipeline IDs only in Plugin::finish.
fn reset_egui_on_recovery(world: &mut World, mut initialized: Local<bool>) {
    if std::mem::replace(&mut *initialized, true) {
        use bevy_egui::render::systems::{EguiRenderData, EguiTransforms};
        world.insert_resource(EguiTransforms::default());
        world.insert_resource(EguiRenderData::default());
        world.insert_resource(SpecializedRenderPipelines::<EguiPipeline>::default());
    }
}

fn render_error(error: &RenderError, main: &mut World, render: &mut World) -> RenderErrorPolicy {
    let dx12 = main
        .get_resource::<RenderAdapterInfo>()
        .is_some_and(|a| Backends::from(a.backend).contains(Backends::DX12));
    let mut state = main.resource_mut::<WindowState>();
    if state.fatal {
        return RenderErrorPolicy::StopRendering;
    }
    let resize_error = dx12
        && matches!(error.ty, ErrorType::Validation)
        && error.description.contains("Surface::configure")
        && error.description.contains("Invalid surface");
    if resize_error && state.previous_settings.is_some() {
        return RenderErrorPolicy::StopRendering;
    }
    if resize_error && state.restore_frames > 0 && state.attempts < 2 {
        state.attempts += 1;
        state.restore_frames = 6;
        if state.attempts == 1 {
            record("graphics: retrying DX12 surface after restore");
            render.resource_mut::<SurfaceState>().retry = true;
            return RenderErrorPolicy::Ignore;
        }
        record("graphics: surface retry failed, rebuilding DX12 device once");
        crate::cad_file::emergency_backup(main.resource::<ViewerState>());
        render.resource_mut::<ViewTargetAttachments>().clear();
        let mut query =
            render.query_filtered::<Entity, Or<(With<ViewTarget>, With<SurfaceData>)>>();
        let entities: Vec<_> = query.iter(render).collect();
        for entity in entities {
            render
                .entity_mut(entity)
                .remove::<(ViewTarget, ExtractedWindow, SurfaceData)>();
        }
        let mut settings = graphics_backend::renderer_settings();
        settings.backends = Some(Backends::DX12);
        return RenderErrorPolicy::Recover(settings.into());
    }
    state.fatal = true;
    record(format_args!("graphics: unrecoverable {error:?}"));
    let backup = crate::cad_file::emergency_backup(main.resource::<ViewerState>());
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("图形设备异常")
        .set_description(format!(
            "渲染无法继续，请重新启动程序。\n{backup}\n错误详情见 startup.log。"
        ))
        .show();
    main.write_message(AppExit::error());
    RenderErrorPolicy::StopRendering
}
