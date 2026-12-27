//! Swanomaly Miner desktop app (§17.3, ADR 0043): a Tauri 2 window over `swanomaly-desktop-core`, a
//! tray menu with Start, Stop, the rate and the processor temperature, and signed updates checked
//! against the release key built into `tauri.conf.json` (ADR 0070).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use swanomaly_desktop_core::instance::Instance;
use swanomaly_desktop_core::vault::SecretStore;
use swanomaly_desktop_core::{App, LogBuffer, autostart, devices};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, State};
#[cfg(feature = "updater")]
use tauri_plugin_updater::UpdaterExt;

/// The one command the window calls: the core's dispatcher (typed on the React side). Updates are
/// the shell's own: the updater verifies the download's minisign signature against the embedded
/// key before installing, and refuses anything else.
#[tauri::command]
async fn call(app: AppHandle, core: State<'_, Arc<App>>, cmd: String, args: Value) -> Result<Value, String> {
    match cmd.as_str() {
        "update_check" => update_check(&app).await,
        "update_install" => update_install(&app).await,
        _ => core.dispatch(&cmd, args).await,
    }
}

/// Builds without the `updater` feature (the default until its TLS root list is cleared,
/// ADR 0070) answer that updates come from the download page.
#[cfg(not(feature = "updater"))]
#[allow(clippy::unused_async)] // Same signature as the updater build.
async fn update_check(_app: &AppHandle) -> Result<Value, String> {
    Err("this build has no updater: download new versions from the website".into())
}

#[cfg(not(feature = "updater"))]
#[allow(clippy::unused_async)] // Same signature as the updater build.
async fn update_install(_app: &AppHandle) -> Result<Value, String> {
    Err("this build has no updater: download new versions from the website".into())
}

#[cfg(feature = "updater")]
async fn update_check(app: &AppHandle) -> Result<Value, String> {
    let current = app.package_info().version.to_string();
    let update =
        app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| format!("update check failed: {e}"))?;
    // The version in the list must be the one the release key signed, and newer than this one (review 2026-12-19, S-3).
    if let Some(u) = &update {
        swanomaly_desktop_core::update_guard::accept_update(&current, &u.version, &u.signature)
            .map_err(|e| format!("the update was refused: {e}"))?;
    }
    Ok(serde_json::json!({
        "current": current,
        "available": update.map(|u| serde_json::json!({
            "version": u.version,
            "date": u.date.map(|d| d.to_string()),
            "notes": u.body,
        })),
    }))
}

#[cfg(feature = "updater")]
async fn update_install(app: &AppHandle) -> Result<Value, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let Some(update) = updater.check().await.map_err(|e| format!("update check failed: {e}"))? else {
        return Err("no update is available".into());
    };
    let version = update.version.clone();
    swanomaly_desktop_core::update_guard::accept_update(
        &app.package_info().version.to_string(),
        &version,
        &update.signature,
    )
    .map_err(|e| format!("the update was refused: {e}"))?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| format!("the update was not installed: {e}"))?;
    tracing::info!(%version, "update installed; restarting");
    app.restart();
}

/// Brings the window in front: another start of the app asked for it.
fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        // On top for an instant, so that Windows does not leave it behind the other windows.
        let _ = w.set_always_on_top(true);
        let _ = w.set_always_on_top(false);
        let _ = w.set_focus();
    }
}

/// Hashes per second with the usual prefixes (one hash is one attempt, an internal working paper); integer arithmetic only.
fn hashrate_label(per_second: u64) -> String {
    const UNITS: [&str; 7] = ["H/s", "kH/s", "MH/s", "GH/s", "TH/s", "PH/s", "EH/s"];
    let mut hundredths = u128::from(per_second) * 100;
    let mut unit = 0;
    while hundredths >= 100_000 && unit < UNITS.len() - 1 {
        hundredths /= 1000;
        unit += 1;
    }
    let name = UNITS.get(unit).copied().unwrap_or("H/s");
    let (whole, frac) = (hundredths / 100, hundredths % 100);
    if frac == 0 { format!("{whole} {name}") } else { format!("{whole}.{frac:02} {name}") }
}

fn tray(app: &tauri::App, core: &Arc<App>) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "status", "Stopped", false, None::<&str>)?;
    let start = MenuItem::with_id(app, "start", "Start mining", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop mining", true, None::<&str>)?;
    let show = MenuItem::with_id(app, "show", "Open Swanomaly Miner", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&status, &start, &stop, &show, &quit])?;
    let on_menu = Arc::clone(core);
    let mut builder = TrayIconBuilder::new().menu(&menu).tooltip("Swanomaly Miner").on_menu_event(move |app, event| {
        let core = Arc::clone(&on_menu);
        match event.id().as_ref() {
            "start" => {
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = core.dispatch("miner_start", Value::Null).await {
                        tracing::warn!("start from the tray: {e}");
                    }
                });
            }
            "stop" => {
                tauri::async_runtime::spawn(async move {
                    let _ = core.dispatch("miner_stop", Value::Null).await;
                });
            }
            "show" => show_window(app),
            "quit" => app.exit(0),
            _ => {}
        }
    });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    // Rate and processor temperature (where the system reports it to applications).
    let watch = Arc::clone(core);
    tauri::async_runtime::spawn(async move {
        loop {
            let m = watch.miner_status();
            let temp = devices::cpu_temperature().map_or_default(|c| format!(" · CPU {c} °C"));
            let text = if m.running {
                format!("Mining: {}{temp}", hashrate_label(m.attempts_per_second))
            } else {
                format!("Stopped{temp}")
            };
            let _ = status.set_text(text);
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let logs = LogBuffer::default();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(logs.clone())
        .with_ansi(false)
        .init();
    let builder = tauri::Builder::default();
    #[cfg(feature = "updater")]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    // Started by Windows at sign-in (the user's choice): the window starts minimised and mining resumes if it was on.
    let at_sign_in = std::env::args().any(|a| a == autostart::ARG);
    builder
        .setup(move |app| {
            let dir = app.path().app_data_dir()?;
            // One app on this data folder: two would run two nodes and two miners on it. A second start shows the first one.
            let Some(instance) = Instance::claim(&dir)? else {
                if !at_sign_in {
                    Instance::ask_to_show(&dir)?;
                }
                std::process::exit(0);
            };
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    if instance.asked_to_show() {
                        show_window(&handle);
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            });
            // The OS keychain, unless a headless run names a directory (CI, the devnet check).
            let secrets = std::env::var_os("SWANOMALY_DESKTOP_SECRETS_DIR")
                .map_or(SecretStore::Keychain, |d| SecretStore::Dir(d.into()));
            let core = Arc::new(App::with_default(
                dir,
                secrets,
                logs.clone(),
                swanomaly_desktop_core::AppConfig::first_run(&swanomaly_desktop_core::network_dir()),
            ));
            tray(app, &core)?;
            if at_sign_in {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.minimize();
                }
                let resumed = Arc::clone(&core);
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = resumed.resume_mining() {
                        tracing::warn!("mining was not resumed: {e}");
                    }
                });
            }
            app.manage(core);
            tracing::info!("desktop app ready");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![call])
        .run(tauri::generate_context!())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::hashrate_label;

    #[test]
    fn hash_rates_take_the_usual_prefixes() {
        assert_eq!(hashrate_label(0), "0 H/s");
        assert_eq!(hashrate_label(999), "999 H/s");
        assert_eq!(hashrate_label(1_000), "1 kH/s");
        assert_eq!(hashrate_label(1_500), "1.50 kH/s");
        assert_eq!(hashrate_label(12_345_678), "12.34 MH/s");
        assert_eq!(hashrate_label(u64::MAX), "18.44 EH/s");
    }

    /// The window loads the interface built by the front end, and the config names the NSIS per-user installer that
    /// the Windows release script produces without asking for administrator rights.
    #[test]
    fn the_bundle_config_is_per_user_nsis() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        assert_eq!(conf["bundle"]["windows"]["nsis"]["installMode"], "currentUser");
        assert!(conf["bundle"]["targets"].as_array().is_some_and(|t| t.iter().any(|x| x == "nsis")));
        assert_eq!(conf["version"], env!("CARGO_PKG_VERSION"));
        // It names the data folders on every user's computer: final, approved by the founder on 2026-12-25.
        assert_eq!(conf["identifier"], "org.swanomaly.miner");
        // The uninstaller removes the start-with-Windows entry named after the product.
        assert_eq!(conf["productName"], swanomaly_desktop_core::autostart::ENTRY);
    }
}
