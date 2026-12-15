//! Best-effort startup diagnostics, including release builds without a console.
use bevy::log::{
    tracing::{field::Field, Event, Level},
    tracing_subscriber::{layer::Context, Layer, Registry},
};
use std::{
    env, fmt,
    fs::{self, File},
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
    time::Instant,
};

static LOG: OnceLock<(File, Instant)> = OnceLock::new();

fn open(directory: PathBuf) -> Option<File> {
    fs::create_dir_all(&directory).ok()?;
    let path = directory.join("startup.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() >= 256 * 1024) {
        let _ = fs::rename(&path, directory.join("startup.previous.log"));
    }
    File::options().create(true).append(true).open(path).ok()
}

pub fn init(started: Instant) {
    let file = env::current_exe()
        .ok()
        .and_then(|exe| open(exe.parent()?.to_owned()))
        .or_else(|| open(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("CADCAM-Rust")))
        .or_else(|| open(env::temp_dir().join("CADCAM-Rust")));
    let Some(file) = file else { return };
    let _ = LOG.set((file, started));
    let original = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        record(format_args!(
            "PANIC thread={:?} {info}",
            std::thread::current().name()
        ));
        original(info);
    }));
    record(format_args!(
        "=== START {} v{} {} {}-{} cpu={} ===",
        time::OffsetDateTime::now_utc(),
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        env::consts::OS,
        env::consts::ARCH,
        env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(),
    ));
    #[cfg(target_arch = "x86_64")]
    record(format_args!(
        "CPU sse4.2={} avx={} avx2={}",
        is_x86_feature_detected!("sse4.2"),
        is_x86_feature_detected!("avx"),
        is_x86_feature_detected!("avx2"),
    ));
}

pub fn record(message: impl fmt::Display) {
    let Some((file, started)) = LOG.get() else {
        return;
    };
    // One unbuffered append per event, even when the renderer and loader run concurrently.
    let mut line = format!(
        "[{} +{}ms] {message}",
        std::process::id(),
        started.elapsed().as_millis()
    );
    line.truncate(line.floor_char_boundary(8192));
    line.push('\n');
    let mut output = file;
    let _ = output.write_all(line.as_bytes());
}

pub fn before_renderer(_: &mut bevy::app::App) {
    record(format_args!(
        "main: starting RenderPlugin backend={}",
        crate::graphics_backend::active_label()
    ));
}

pub fn after_renderer(_: &mut bevy::app::App) {
    record("main: RenderPlugin initialized");
}

pub struct EngineLog;

impl Layer<Registry> for EngineLog {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, Registry>) {
        static MESSAGES: AtomicUsize = AtomicUsize::new(0);
        static ERRORS: AtomicUsize = AtomicUsize::new(0);
        let Some((_, started)) = LOG.get() else {
            return;
        };
        let meta = event.metadata();
        // Reserve space for errors even if a driver emits many warnings.
        let count = if *meta.level() == Level::ERROR {
            &ERRORS
        } else if started.elapsed().as_secs() < 60 && *meta.level() <= Level::INFO {
            &MESSAGES
        } else {
            return;
        };
        if count.fetch_add(1, Ordering::Relaxed) >= 32 {
            return;
        }
        let mut text = format!("{} {}", meta.level(), meta.target());
        event.record(&mut |field: &Field, value: &dyn fmt::Debug| {
            use fmt::Write;
            let _ = write!(text, " {}={value:?}", field.name());
        });
        record(text);
    }
}
