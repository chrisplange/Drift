//! Browser entry point. Build and serve with `trunk serve` from this directory.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented
)]

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;
    use eframe::web_sys;

    eframe::WebLogger::init(log::LevelFilter::Info).ok();

    let Some(window) = web_sys::window() else {
        log::error!("Drift failed to start: there is no window (not running in a page)");
        return;
    };
    let mut web_options = eframe::WebOptions::default();
    let search = window.location().search().unwrap_or_default();
    // `?backend=webgl` forces the WebGL2 fallback, for testing browsers without WebGPU.
    if search.contains("backend=webgl")
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) =
            &mut web_options.wgpu_options.wgpu_setup
    {
        setup.instance_descriptor.backends = eframe::egui_wgpu::wgpu::Backends::GL;
    }

    wasm_bindgen_futures::spawn_local(async move {
        let Some(document) = window.document() else {
            log::error!("Drift failed to start: the window has no document");
            return;
        };
        let canvas = match document.get_element_by_id("drift_canvas") {
            Some(element) => element.dyn_into::<web_sys::HtmlCanvasElement>(),
            None => {
                log::error!("Drift failed to start: the page has no #drift_canvas");
                return;
            }
        };
        let Ok(canvas) = canvas else {
            log::error!("Drift failed to start: #drift_canvas is not a canvas");
            return;
        };

        let failed = |why: &str| {
            if let Some(loading) = document.get_element_by_id("loading") {
                loading.set_inner_html(why);
            }
        };

        // The fonts drawings are set in are files beside this one, asked for by the page while
        // this was on its way.
        if let Err(err) = drift_app::fonts::load_fonts().await {
            log::error!("Drift failed to start: {err}");
            failed(
                "<p>Drift failed to start: its fonts didn't load.</p>\
                 <p>Check your connection and reload the page.</p>",
            );
            return;
        }

        // `?bench` logs solver timings to the console at startup (works even in a hidden tab).
        if search.contains("bench") {
            for line in drift_app::run_benchmark() {
                log::info!("solver benchmark: {line}");
            }
        }

        let result = eframe::WebRunner::new()
            .start(
                canvas,
                web_options,
                Box::new(|cc| Ok(Box::new(drift_app::DriftApp::new(cc)))),
            )
            .await;

        match result {
            Ok(()) => {
                if let Some(loading) = document.get_element_by_id("loading") {
                    loading.remove();
                }
            }
            Err(err) => {
                log::error!("Drift failed to start: {err:?}");
                failed(
                    "<p>Drift failed to start.</p>\
                     <p>Your browser may not support WebGPU or WebGL2. \
                     See the developer console for details.</p>",
                );
            }
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!(
        "drift-web is the browser build: run `trunk serve` in apps/web.\n\
         For the desktop app, run `cargo run -p drift`."
    );
}
