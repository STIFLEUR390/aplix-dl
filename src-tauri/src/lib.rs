mod engine;
mod semantic;

use engine::{Diagnostic, JobEventPayload, Options, Playlist, Probe};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_sentry::{JavaScriptOptions, Options as SentryOptions, Sentry};

/// DSN du collecteur Rustrak (clé publique, sans secret).
const SENTRY_DSN: &str = "https://4ec2f60eab9a460c877941231e6cd30b@rustrak-api.applix.fr/11";

#[derive(Default)]
struct Jobs(Mutex<HashMap<String, u32>>);

#[tauri::command]
fn diagnose() -> Diagnostic {
    engine::diagnostic()
}

#[tauri::command(async)]
fn probe(url: String) -> Result<Probe, String> {
    engine::probe(&url).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async)]
fn playlist(url: String) -> Result<Playlist, String> {
    engine::playlist(&url).map_err(|e| format!("{e:#}"))
}

/// Filtre sémantique des titres d'une playlist (potion-base-2M embarqué).
/// Retourne les indices des vidéos qui correspondent à la recherche.
#[tauri::command(async)]
fn filter_playlist(query: String, titles: Vec<String>) -> Vec<usize> {
    semantic::filter_titles(&titles, &query, 0.8)
}

#[tauri::command]
fn download(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    url: String,
    opts: Options,
) -> Result<String, String> {
    let handle = app.clone();
    let job = engine::start(&url, &opts, move |id, event| {
        let _ = handle.emit(
            "job",
            JobEventPayload {
                id: id.to_string(),
                event,
            },
        );
    })
    .map_err(|e| format!("{e:#}"))?;

    jobs.0.lock().unwrap().insert(job.id.clone(), job.pid);
    Ok(job.id)
}

#[tauri::command]
fn cancel(jobs: State<'_, Jobs>, id: String) {
    if let Some(pid) = jobs.0.lock().unwrap().remove(&id) {
        engine::cancel(pid);
    }
}

#[tauri::command]
fn reveal(app: AppHandle, path: String) -> Result<(), String> {
    let dir = if path.is_empty() {
        engine::default_out_dir()
    } else {
        engine::parent_dir(Path::new(&path))
    };
    app.opener()
        .open_path(dir.to_string_lossy().into_owned(), None::<String>)
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Le plugin est à la fois une intégration Sentry (métadonnées tauri, contexte
    // app/runtime/webview) et le plugin Tauri qui relaie les événements du webview.
    // Injection JS désactivée : le front initialise `@sentry/vue` lui-même
    // (src/lib/sentry.ts) mais garde le transport du plugin, qui passe par Rust.
    let sentry_plugin = Sentry::with_options(SentryOptions {
        javascript: JavaScriptOptions::no_injection(),
        ..Default::default()
    });
    let options = sentry::ClientOptions::new()
        .add_integration(sentry_plugin.clone())
        .dsn(SENTRY_DSN)
        .maybe_release(sentry::release_name!())
        .environment(if cfg!(debug_assertions) {
            "development"
        } else {
            "production"
        })
        .auto_session_tracking(true);
    // Minidump : capture les crashes natifs via un processus rapporteur séparé.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    let options =
        options.add_integration(sentry::integrations::minidump::MinidumpIntegration::new());
    let _guard = sentry::init(options);

    let builder = tauri::Builder::default()
        .plugin(sentry_plugin)
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(debug_assertions)]
    let builder = builder.plugin(tauri_plugin_mcp_bridge::init());
    builder
        .manage(Jobs::default())
        .invoke_handler(tauri::generate_handler![
            diagnose,
            probe,
            playlist,
            filter_playlist,
            download,
            cancel,
            reveal
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
