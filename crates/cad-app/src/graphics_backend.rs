//! Choose the graphics backend without user interaction, falling back to DX12
//! when the previous startup did not finish graphics initialization.
use bevy::{
    prelude::Res,
    render::{
        renderer::RenderAdapterInfo,
        settings::{Backends, WgpuLimits, WgpuSettings},
    },
};
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf, sync::OnceLock};

use crate::startup_log;

const PREFERENCE_FILE: &str = "graphics.toml";
const PENDING_FILE: &str = "graphics.pending";
const DX12: &str = "dx12";

#[derive(Default, Serialize, Deserialize)]
struct Preference {
    #[serde(default)]
    backend: String,
}

static LABEL: OnceLock<String> = OnceLock::new();
static INITIALIZED_DX12: OnceLock<bool> = OnceLock::new();

fn preference_path() -> PathBuf {
    crate::gcode_config_path().with_file_name(PREFERENCE_FILE)
}

fn pending_path() -> PathBuf {
    crate::gcode_config_path().with_file_name(PENDING_FILE)
}

pub fn active_label() -> &'static str {
    LABEL.get().map(String::as_str).unwrap_or("auto")
}

fn read_preference() -> Option<String> {
    let path = preference_path();
    let text = fs::read_to_string(&path).ok()?;
    match toml::from_str::<Preference>(&text) {
        Ok(preference) if preference.backend.is_empty() => None,
        Ok(preference) => Some(preference.backend),
        Err(error) => {
            startup_log::record(format_args!(
                "graphics: ignoring invalid preference {}: {error}",
                path.display()
            ));
            None
        }
    }
}

fn save_preference(backend: &str) -> std::io::Result<()> {
    let path = preference_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        &path,
        format!(
            "# Automatically maintained by CAD/CAM. Delete this file to restore automatic backend selection.\nbackend = \"{backend}\"\n"
        ),
    )
}

fn write_pending(requested: &str) {
    let path = pending_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(error) = fs::write(&path, format!("requested = \"{requested}\"\n")) {
        startup_log::record(format_args!(
            "graphics: cannot write pending marker {}: {error}",
            path.display()
        ));
    }
}

fn clear_pending(reason: &str) {
    match fs::remove_file(pending_path()) {
        Ok(()) => startup_log::record(format_args!("graphics: pending marker cleared ({reason})")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => startup_log::record(format_args!(
            "graphics: cannot clear pending marker: {error}"
        )),
    }
}

/// Prepare renderer settings and record that a graphics initialization attempt
/// has started. The marker stays on disk until the first frame is submitted, so
/// a crash or kill during initialization switches the next launch to DX12.
pub fn prepare() -> WgpuSettings {
    let mut settings = WgpuSettings::default();
    // The viewer only submits gizmos and egui. Disabling storage buffers and
    // storage textures keeps Bevy from compiling unused compute pipelines for
    // atmosphere, SSAO, GPU light clustering and environment-map generation.
    // This matters most on old integrated GPUs, where those background shader
    // compiles delay the first frame by several seconds.
    settings.constrained_limits = Some(WgpuLimits {
        max_storage_buffers_per_shader_stage: 0,
        max_storage_textures_per_shader_stage: 0,
        ..WgpuLimits::unlimited()
    });

    let env_backend = env::var("WGPU_BACKEND")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let preference = read_preference();
    let pending = pending_path().is_file();
    let remembered_dx12 = preference
        .as_deref()
        .is_some_and(|backend| backend.eq_ignore_ascii_case(DX12));

    let (label, source, requested) = if let Some(value) = env_backend {
        // The compatibility launcher and other explicit overrides stay in charge.
        (
            format!("{value} (WGPU_BACKEND)"),
            "manual",
            "environment".to_string(),
        )
    } else if remembered_dx12 {
        settings.backends = Some(Backends::DX12);
        ("dx12 (remembered)".to_string(), "saved", "dx12".to_string())
    } else if pending {
        settings.backends = Some(Backends::DX12);
        startup_log::record(
            "graphics: previous startup did not finish graphics initialization; falling back to DX12",
        );
        (
            "dx12 (fallback)".to_string(),
            "previous attempt failed",
            "dx12".to_string(),
        )
    } else {
        ("auto".to_string(), "default", "auto".to_string())
    };

    let _ = LABEL.set(label.clone());
    startup_log::record(format_args!(
        "graphics: using {label} source={source}{}",
        if pending {
            " (previous attempt unfinished)"
        } else {
            ""
        }
    ));
    write_pending(&requested);
    settings
}

/// Runs at startup after the renderer has initialized, so the adapter's actual
/// backend is known. The pending marker remains until the first frame succeeds.
pub fn initialized(adapter: Option<Res<RenderAdapterInfo>>) {
    let Some(adapter) = adapter else {
        startup_log::record("graphics: renderer initialized without adapter information");
        return;
    };
    let dx12 = Backends::from(adapter.backend).contains(Backends::DX12);
    let _ = INITIALIZED_DX12.set(dx12);
    startup_log::record(format_args!(
        "graphics: initialized backend={:?} adapter={}",
        adapter.backend, adapter.name
    ));
}

/// Called after the first render submission. Only a backend that reached this
/// point has successfully started, so this is when DX12 is remembered.
pub fn first_frame_submitted() {
    if INITIALIZED_DX12.get().copied().unwrap_or(false) {
        match save_preference(DX12) {
            Ok(()) => startup_log::record("graphics: DX12 remembered for future launches"),
            Err(error) => startup_log::record(format_args!(
                "graphics: cannot save DX12 preference: {error}"
            )),
        }
    }
    clear_pending("first frame submitted");
}

/// A clean exit before the first frame must not leave a failure marker behind.
pub fn cleanup() {
    clear_pending("clean exit");
}
