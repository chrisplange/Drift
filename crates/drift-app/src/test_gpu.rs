//! The graphics adapter the UI tests render with, found once per test run.
//!
//! Without an adapter a UI test skips, and says so on the console once per run. With
//! `DRIFT_REQUIRE_GPU=1` (set in CI) it fails instead, so a runner without one can't pass the
//! UI and smoke tests by skipping them. `DRIFT_GPU_FALLBACK=1` limits the tests to software
//! adapters (WARP on Windows, lavapipe on Linux). The adapter used is printed on the console,
//! past the test harness's capture, so it shows in CI logs.
//!
//! The UI tests share a few devices made once per run rather than each making its own
//! ([`setup`], #353).
//!
//! The browser demo's test (`tests/demo.rs`) includes this file too.

use std::io::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use eframe::egui_wgpu::{self, wgpu};

/// UI tests skipped in this run for want of an adapter.
static SKIPPED: AtomicUsize = AtomicUsize::new(0);

fn env_on(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !v.is_empty() && v != "0")
}

/// How many devices the UI tests share. Each test renders on the next one in turn; a few
/// rather than one so tests on parallel threads don't all queue behind one another's frames.
const DEVICES: usize = 4;

/// What the UI tests render with: one of a few devices made once for the whole run
/// ([`shared`]), or, when there's no adapter, egui_kittest's own setup (which then finds none,
/// as before). With `DRIFT_LOG_UI_TESTS=1` it first prints the test's name past the harness's
/// capture, so a test binary that dies mid-run still shows which UI tests had started.
///
/// Each test making and dropping its own device, many at once on parallel threads, crashed the
/// whole test binary under WARP on Windows (#353): exception 0x87D (exit code 2173) from the
/// D3D12 debug layer, or an access violation inside WARP without it.
pub fn setup() -> egui_wgpu::WgpuSetup {
    if env_on("DRIFT_LOG_UI_TESTS") {
        let test = std::thread::current().name().unwrap_or("?").to_owned();
        let _ = writeln!(std::io::stderr(), "UI test starting: {test}");
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    match shared() {
        Some(devices) => {
            let i = NEXT.fetch_add(1, Ordering::Relaxed) % devices.len();
            egui_wgpu::WgpuSetup::Existing(devices[i].clone())
        }
        None => new_setup(),
    }
}

/// egui_kittest's own setup, which picks a software adapter first; with
/// `DRIFT_GPU_FALLBACK=1`, only a software one. Without the driver's validation layer, which
/// debug builds turn on (wgpu's own validation still runs; `WGPU_VALIDATION=1` turns the
/// driver's back on).
fn new_setup() -> egui_wgpu::WgpuSetup {
    let mut setup = egui_kittest::wgpu::default_wgpu_setup();
    if let egui_wgpu::WgpuSetup::CreateNew(new) = &mut setup {
        let flags = &mut new.instance_descriptor.flags;
        flags.remove(wgpu::InstanceFlags::VALIDATION | wgpu::InstanceFlags::GPU_BASED_VALIDATION);
        *flags = flags.with_env();
    }
    if env_on("DRIFT_GPU_FALLBACK")
        && let egui_wgpu::WgpuSetup::CreateNew(new) = &mut setup
        && let Some(pick) = new.native_adapter_selector.clone()
    {
        new.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
            let software: Vec<wgpu::Adapter> = adapters
                .iter()
                .filter(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)
                .cloned()
                .collect();
            pick(&software, surface)
        }));
    }
    setup
}

/// The devices every UI test in this run shares, made once from [`new_setup`] and kept to the
/// end of the run: `None` when there's no adapter or it gives no device. wgpu's handles are
/// shared between threads, and each test still gets its own egui renderer and textures.
fn shared() -> Option<&'static [egui_wgpu::WgpuSetupExisting]> {
    static SHARED: OnceLock<Option<Vec<egui_wgpu::WgpuSetupExisting>>> = OnceLock::new();
    SHARED.get_or_init(make_shared).as_deref()
}

/// The shared devices. Their instance has only the picked adapter's backend: egui lists every
/// adapter of the instance whenever a test's renderer starts, and listing GL adapters from
/// many threads at once times out on the GL context lock ("Could not lock adapter context").
fn make_shared() -> Option<Vec<egui_wgpu::WgpuSetupExisting>> {
    let egui_wgpu::WgpuSetup::CreateNew(new) = new_setup() else {
        return None;
    };
    let pick = new.native_adapter_selector.clone()?;
    let choose = |backends: wgpu::Backends| {
        let mut only = new.clone();
        only.instance_descriptor.backends = backends;
        let instance = pollster::block_on(egui_wgpu::WgpuSetup::CreateNew(only).new_instance());
        let adapters = pollster::block_on(instance.enumerate_adapters(backends));
        let adapter = pick(&adapters, None).ok()?;
        Some((instance, adapter))
    };
    let backend = choose(new.instance_descriptor.backends)?
        .1
        .get_info()
        .backend;
    let (instance, adapter) = choose(wgpu::Backends::from(backend))?;
    (0..DEVICES)
        .map(|_| {
            let (device, queue) =
                pollster::block_on(adapter.request_device(&(new.device_descriptor)(&adapter)))
                    .ok()?;
            Some(egui_wgpu::WgpuSetupExisting {
                instance: instance.clone(),
                adapter: adapter.clone(),
                device,
                queue,
            })
        })
        .collect()
}

/// The adapter the shared devices are on, looked up once and printed.
fn adapter() -> Option<&'static wgpu::AdapterInfo> {
    static ADAPTER: OnceLock<Option<wgpu::AdapterInfo>> = OnceLock::new();
    ADAPTER
        .get_or_init(|| {
            let found = shared().map(|devices| devices[0].adapter.get_info());
            if let Some(info) = &found {
                let _ = writeln!(
                    std::io::stderr(),
                    "UI tests render on {} ({:?}, {:?})",
                    info.name,
                    info.backend,
                    info.device_type
                );
            }
            found
        })
        .as_ref()
}

/// Whether a UI test can run here: there's an adapter. Without one it skips, said once per
/// run and counted (or fails, with `DRIFT_REQUIRE_GPU=1`).
pub fn available() -> bool {
    let found = gate(adapter, env_on("DRIFT_REQUIRE_GPU")).is_some();
    if !found {
        let n = SKIPPED.fetch_add(1, Ordering::Relaxed) + 1;
        if n == 1 {
            let _ = writeln!(
                std::io::stderr(),
                "No graphics adapter: UI tests are SKIPPED, not run (DRIFT_REQUIRE_GPU=1 fails \
                 them instead)"
            );
        }
        let test = std::thread::current().name().unwrap_or("?").to_owned();
        eprintln!("skipped UI test {test}: no graphics adapter ({n} skipped so far)");
    }
    found
}

/// The require-GPU rule, with the adapter lookup passed in: what it found, or a panic when
/// nothing was found and `require`.
fn gate<T>(lookup: impl FnOnce() -> Option<T>, require: bool) -> Option<T> {
    let found = lookup();
    assert!(
        found.is_some() || !require,
        "DRIFT_REQUIRE_GPU is set but no graphics adapter was found, so the UI tests can't \
         run. Install a software one (lavapipe on Linux; WARP comes with Windows) rather \
         than unsetting the variable."
    );
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "DRIFT_REQUIRE_GPU is set but no graphics adapter")]
    fn require_gpu_fails_without_an_adapter() {
        gate(|| None::<()>, true);
    }

    #[test]
    fn without_require_gpu_a_missing_adapter_skips() {
        assert_eq!(gate(|| None::<()>, false), None);
    }

    #[test]
    fn an_adapter_runs_the_test_either_way() {
        assert_eq!(gate(|| Some(1), true), Some(1));
        assert_eq!(gate(|| Some(1), false), Some(1));
    }
}
