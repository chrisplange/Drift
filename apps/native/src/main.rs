// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented
)]

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;

#[cfg(target_os = "macos")]
mod macos;

/// The window was last left maximised: it is created at that size, and maximised once it has
/// something to show (see `DriftApp::maximize_when_shown`).
static START_MAXIMIZED: AtomicBool = AtomicBool::new(false);

/// The UI control channel, while it's on (`--control PORT`).
static CONTROL: std::sync::Mutex<Option<drift_app::control::Started>> = std::sync::Mutex::new(None);

fn main() -> eframe::Result {
    // To the console and to drift.log (the release app has no console).
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .target(env_logger::Target::Pipe(Box::new(drift_app::log_writer())))
        .init();

    drift_app::install_crash_log();
    drift_app::start_memory_guard();

    // The window icon (drawn by assets/make_icon.py).
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Drift")
            .with_icon(icon)
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([480.0, 320.0]),
        // After eframe restores the window's last size and place: not maximised yet, since
        // Windows shows a window created maximised before anything is drawn in it.
        window_builder: Some(Box::new(|builder| {
            if builder.maximized == Some(true) {
                START_MAXIMIZED.store(true, Ordering::Relaxed);
                builder.with_maximized(false)
            } else {
                builder
            }
        })),
        ..Default::default()
    };
    let (control, file) = command_line();
    // A soak test (DRIFT_SOAK) keeps its own settings and session, and so does a window a
    // script drives (`--control`), so a demo take never touches the user's own Drift.
    let app_id = if control.is_some() {
        "DriftControl"
    } else if std::env::var_os("DRIFT_SOAK").is_some() {
        "DriftSoak"
    } else {
        "Drift"
    };
    // Windows starts a Drift for each file double-clicked: with one running, the file goes
    // there, as a tab, and this one ends.
    let shares = cfg!(windows) && app_id == "Drift";
    let mut turn = None;
    if shares {
        let opening = file.as_deref().filter(|p| p.is_file());
        turn = drift_app::hand_off::take_turn(opening.is_some());
        if opening.is_some_and(drift_app::hand_off::send) {
            return Ok(());
        }
    }
    // Finder hands files over as an event, not on the command line.
    #[cfg(target_os = "macos")]
    macos::listen_for_opened_files();
    let result = eframe::run_native(
        app_id,
        options,
        Box::new(|cc| {
            if let Some(port) = control {
                let dir = drift_app::control::control_dir()
                    .ok_or("--control: no folder for the token file")?;
                let started = drift_app::control::start(&cc.egui_ctx, port, &dir)?;
                if let Ok(mut s) = CONTROL.lock() {
                    *s = Some(started);
                }
            }
            let mut app = drift_app::DriftApp::new(cc);
            if START_MAXIMIZED.load(Ordering::Relaxed) {
                app.maximize_when_shown();
            }
            // A sketch named on the command line (double-clicked in the file manager on Windows
            // and Linux, or a window started for one) opens.
            if let Some(path) = file
                && path.is_file()
            {
                app.open_file(path);
            }
            if shares {
                drift_app::hand_off::listen();
            }
            drop(turn);
            Ok(Box::new(app))
        }),
    );
    if shares {
        drift_app::hand_off::stop();
    }
    if let Some(started) = CONTROL.lock().ok().and_then(|mut s| s.take()) {
        drift_app::control::stop(&started);
    }
    result
}

/// `--control PORT` (the UI control channel, for demo recordings) and the drawing to open.
fn command_line() -> (Option<u16>, Option<std::path::PathBuf>) {
    let mut control = None;
    let mut file = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--control" {
            match args.next().and_then(|p| p.to_str()?.parse::<u16>().ok()) {
                Some(port) => control = Some(port),
                None => eprintln!("--control needs a port number"),
            }
        } else if file.is_none() {
            file = Some(std::path::PathBuf::from(arg));
        }
    }
    (control, file)
}
