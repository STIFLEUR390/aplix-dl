mod engine;
mod semantic;

use engine::{Diagnostic, JobEventPayload, Options, Playlist, Probe};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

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
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());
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
