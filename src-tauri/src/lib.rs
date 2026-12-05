//! Onde : égaliseur et effets pour tout le son de l'ordinateur (macOS et Windows).

mod dsp;
mod params;
mod platform;
mod settings;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

use params::Params;
use platform::Backend;
use settings::Settings;

struct AppState {
    params: Arc<Params>,
    settings: Mutex<Settings>,
    backend: Mutex<Backend>,
    file: PathBuf,
    error: Mutex<Option<String>>,
}

#[derive(Serialize, Clone)]
struct StateDto {
    settings: Settings,
    running: bool,
    output: String,
    outputs: Vec<String>,
    error: Option<String>,
    platform: &'static str,
    cable_missing: bool,
}

fn snapshot(st: &AppState) -> StateDto {
    let backend = st.backend.lock().unwrap();
    let error = st.error.lock().unwrap().clone().or_else(|| backend.error());
    StateDto {
        settings: st.settings.lock().unwrap().clone(),
        running: backend.running(),
        output: backend.output_name(),
        outputs: backend.outputs(),
        error,
        platform: Backend::PLATFORM,
        cable_missing: backend.cable_missing(),
    }
}

fn set_power(st: &AppState, on: bool) {
    let output = st.settings.lock().unwrap().output.clone();
    let mut backend = st.backend.lock().unwrap();
    let mut error = st.error.lock().unwrap();
    if on {
        match backend.start(output.as_deref()) {
            Ok(()) => *error = None,
            Err(e) => *error = Some(e),
        }
    } else {
        backend.stop();
        *error = None;
    }
    let mut settings = st.settings.lock().unwrap();
    settings.power = on && error.is_none();
    settings.save(&st.file);
}

/// Crêtes (entrée, sortie) depuis le dernier appel, en dBFS (-120 = silence).
#[tauri::command]
fn levels(st: State<'_, AppState>) -> (f32, f32) {
    let (i, o) = st.params.take_levels();
    let db = |v: f32| if v > 1e-6 { 20.0 * v.log10() } else { -120.0 };
    (db(i), db(o))
}

#[tauri::command]
fn get_state(st: State<'_, AppState>) -> StateDto {
    snapshot(&st)
}

#[tauri::command]
fn update_settings(st: State<'_, AppState>, settings: Settings) {
    st.params.store(&settings.snapshot());
    let mut current = st.settings.lock().unwrap();
    // Allumage, sortie et démarrage auto passent par leurs propres commandes.
    let keep = current.clone();
    *current = Settings {
        power: keep.power,
        output: keep.output,
        autostart: keep.autostart,
        first_run_done: keep.first_run_done,
        ..settings
    };
    current.save(&st.file);
}

#[tauri::command]
fn power(st: State<'_, AppState>, on: bool) -> StateDto {
    set_power(&st, on);
    snapshot(&st)
}

#[tauri::command]
fn choose_output(st: State<'_, AppState>, name: Option<String>) -> StateDto {
    let was_running = st.backend.lock().unwrap().running();
    {
        let mut settings = st.settings.lock().unwrap();
        settings.output = name;
        settings.save(&st.file);
    }
    if was_running {
        st.backend.lock().unwrap().stop();
        set_power(&st, true);
    }
    snapshot(&st)
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> StateDto {
    let launcher = app.autolaunch();
    let _ = if on { launcher.enable() } else { launcher.disable() };
    let st = app.state::<AppState>();
    {
        let mut settings = st.settings.lock().unwrap();
        settings.autostart = launcher.is_enabled().unwrap_or(on);
        settings.save(&st.file);
    }
    snapshot(&st)
}

/// Windows : installe VB-CABLE (demande d'autorisation administrateur), puis allume Onde.
#[tauri::command]
async fn install_cable(app: AppHandle) -> StateDto {
    let script = app
        .path()
        .resource_dir()
        .map(|d| d.join("install-vbcable.ps1"))
        .unwrap_or_default();
    let result = tauri::async_runtime::spawn_blocking(move || platform::install_cable(&script))
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    let st = app.state::<AppState>();
    match result {
        Ok(()) => set_power(&st, true),
        Err(e) => *st.error.lock().unwrap() = Some(e),
    }
    snapshot(&st)
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Ouvrir Onde", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Activer / désactiver", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quitter Onde", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &toggle, &quit])?;
    let mut tray = TrayIconBuilder::with_id("onde")
        .tooltip("Onde")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_window(app),
            "toggle" => {
                let st = app.state::<AppState>();
                let on = !st.backend.lock().unwrap().running();
                set_power(&st, on);
                let _ = app.emit("state", snapshot(&st));
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            let file = dir.join("settings.json");
            let mut settings = Settings::load(&file);
            // Premier lancement après l'installation : tout se met en route seul
            // (allumage + lancement à l'ouverture de session).
            if !settings.first_run_done {
                settings.first_run_done = true;
                settings.power = true;
                settings.autostart = app.autolaunch().enable().is_ok();
                settings.save(&file);
            }
            let params = Arc::new(Params::new());
            params.store(&settings.snapshot());
            let backend = Backend::new(params.clone());
            let power_on = settings.power;
            app.manage(AppState {
                params,
                settings: Mutex::new(settings),
                backend: Mutex::new(backend),
                file,
                error: Mutex::new(None),
            });
            if power_on {
                set_power(&app.state::<AppState>(), true);
            }
            // Diagnostic : ONDE_LEVELS=1 écrit les crêtes (dBFS) chaque seconde sur stderr.
            if std::env::var_os("ONDE_LEVELS").is_some() {
                let handle = app.handle().clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    let st = handle.state::<AppState>();
                    let (i, o) = st.params.take_levels();
                    let running = st.backend.lock().map(|b| b.running()).unwrap_or(false);
                    eprintln!("running={running} in={:.1} dBFS out={:.1} dBFS",
                        20.0 * i.max(1e-6).log10(), 20.0 * o.max(1e-6).log10());
                });
            }
            build_tray(app.handle())?;
            // Lancé à l'ouverture de session : discret, dans la barre des menus seulement.
            if !std::env::args().any(|a| a == "--hidden") {
                show_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Fermer la fenêtre ne coupe pas le son : Onde reste dans la barre des menus.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![levels, get_state, update_settings, power, choose_output, set_autostart, install_cable])
        .build(tauri::generate_context!())
        .expect("impossible de lancer Onde");

    app.run(|app, event| match event {
        RunEvent::Exit => {
            // Rend le son normal (Mac : retire le tap ; Windows : remet la vraie sortie).
            if let Some(st) = app.try_state::<AppState>() {
                st.backend.lock().unwrap().stop();
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_window(app),
        _ => {}
    });
}
