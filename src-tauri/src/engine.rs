//! Moteur de téléchargement — indépendant de Tauri, testable seul.
//!
//! Le produit (UI, file d'attente, progression, préférences) est à nous ; l'extraction
//! des sites est déléguée à yt-dlp et le muxage à ffmpeg, comme le fait 4K Video
//! Downloader avec son propre moteur.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// H.264 + AAC : la combinaison que tous les lecteurs et téléviseurs avalent.
const COMPAT: &str = "[vcodec^=avc1]+ba[acodec^=mp4a]";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// `best`, `worst`, une hauteur (`2160`..`360`) ou un sélecteur yt-dlp brut.
    pub quality: String,
    /// Format audio seul (`mp3`, `m4a`, `flac`, `opus`…). `None` = vidéo.
    pub audio: Option<String>,
    /// Langues de sous-titres (`fr`, `fr,en`). `None`/vide = aucun.
    pub subs: Option<String>,
    /// Langue préférée des métadonnées et de la piste audio.
    pub lang: Option<String>,
    pub thumb: bool,
    pub out_dir: Option<PathBuf>,
    pub name: String,
    pub no_playlist: bool,
    /// Découpe le fichier en pistes selon les chapitres de la vidéo.
    pub split_chapters: bool,
    /// Chapitres écrits dans le fichier final (`--embed-chapters`).
    pub embed_chapters: bool,
    /// SponsorBlock : `None` = désactivé, `Some("mark")` ou `Some("remove")`.
    pub sponsorblock: Option<String>,
    /// Espace les requêtes (`--sleep-requests`) pour éviter les HTTP 429.
    pub slow_mode: bool,
    /// Indices à télécharger dans une playlist, syntaxe yt-dlp (`1-3,7`). `None` = tout.
    pub playlist_items: Option<String>,
    pub cookies: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            quality: "best".into(),
            audio: None,
            subs: Some("fr".into()),
            lang: Some("fr".into()),
            thumb: false,
            out_dir: None,
            name: "%(title)s.%(ext)s".into(),
            no_playlist: false,
            split_chapters: false,
            embed_chapters: false,
            sponsorblock: None,
            slow_mode: false,
            playlist_items: None,
            cookies: None,
        }
    }
}

/// Sélecteur `-f` correspondant à la qualité demandée (`None` = sélecteur brut).
pub fn video_selector(quality: &str) -> Option<String> {
    let q = quality.trim().to_ascii_lowercase();
    let h = q.parse::<u32>().ok().filter(|h| (144..=4320).contains(h));
    match (q.as_str(), h) {
        ("best", _) => Some(format!("bv*{COMPAT}/bv*+ba/b")),
        ("worst", _) => Some("wv*+wa/w".to_string()),
        (_, Some(h)) => Some(format!(
            "bv*[height<={h}]{COMPAT}/bv*[height<={h}]+ba/b[height<={h}]"
        )),
        _ => None,
    }
}

pub fn build_args(opts: &Options, url: &str) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();

    // yt-dlp a besoin d'un runtime JS pour déchiffrer YouTube ; sans lui des formats disparaissent.
    if let Some(rt) = js_runtime() {
        a.push("--js-runtimes".into());
        a.push(rt);
    }

    match opts.audio.as_deref().filter(|f| !f.is_empty()) {
        Some(fmt) => {
            a.push("-x".into());
            a.push("--audio-format".into());
            a.push(fmt.to_string());
            if fmt != "best" {
                a.push("--audio-quality".into());
                a.push("0".into());
            }
        }
        None => {
            a.push("-f".into());
            a.push(video_selector(&opts.quality).unwrap_or_else(|| opts.quality.clone()));
        }
    }

    a.push("--merge-output-format".into());
    a.push("mp4".into());
    a.push("--embed-metadata".into());
    if opts.embed_chapters {
        a.push("--embed-chapters".into());
    }
    // SponsorBlock est intégré à yt-dlp (pas un plugin externe).
    let categories = "sponsor,selfpromo,interaction,intro,outro";
    match opts.sponsorblock.as_deref().map(str::trim) {
        Some("mark") => {
            a.push("--sponsorblock-mark".into());
            a.push(categories.into());
        }
        Some("remove") => {
            a.push("--sponsorblock-remove".into());
            a.push(categories.into());
        }
        _ => {}
    }

    // Français par défaut : métadonnées YouTube, puis préférence de piste audio.
    if let Some(lang) = opts.lang.as_deref().filter(|l| !l.is_empty()) {
        a.push("--extractor-args".into());
        a.push(format!("youtube:lang={lang}"));
        a.push("-S".into());
        a.push(format!("lang:{lang}"));
    }

    if let Some(langs) = opts.subs.as_deref().filter(|s| !s.is_empty()) {
        a.push("--write-subs".into());
        a.push("--sub-langs".into());
        a.push(langs.to_string());
        a.push("--convert-subs".into());
        a.push("srt".into());
    }
    if opts.thumb {
        a.push("--write-thumbnail".into());
    }
    if opts.no_playlist {
        a.push("--no-playlist".into());
    }
    if opts.split_chapters {
        a.push("--split-chapters".into());
    }
    if let Some(items) = opts
        .playlist_items
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        a.push("--playlist-items".into());
        a.push(items.trim().to_string());
    }
    if let Some(c) = opts
        .cookies
        .as_deref()
        .filter(|p| !p.as_os_str().is_empty())
    {
        a.push("--cookies".into());
        a.push(c.to_string_lossy().into_owned());
    }
    // Reprises : les erreurs 429/5xx sont fréquentes, on réessaie avec un délai croissant.
    for arg in [
        "--retries",
        "10",
        "--fragment-retries",
        "10",
        "--extractor-retries",
        "3",
        "--retry-sleep",
        "linear=5:60",
    ] {
        a.push(arg.into());
    }
    if opts.slow_mode {
        a.push("--sleep-requests".into());
        a.push("2".into());
    }
    // Sans dossier explicite, yt-dlp écrirait dans le cwd de l'app : on force Téléchargements.
    a.push("-P".into());
    a.push(
        opts.out_dir
            .clone()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(default_out_dir)
            .to_string_lossy()
            .into_owned(),
    );
    a.push("-o".into());
    // `chapter:` fait nommer chaque piste d'après son chapitre ; le préfixe n'est valable qu'en tête.
    if opts.split_chapters && !opts.name.starts_with("chapter:") {
        a.push(format!("chapter:{}", opts.name));
    } else {
        a.push(opts.name.clone());
    }
    a.push("--no-overwrites".into());
    a.push("--concurrent-fragments".into());
    a.push("4".into());
    a.push("--newline".into());
    a.push(url.to_string());
    a
}

pub fn default_out_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    ["Téléchargements", "Downloads", "Téléchargement"]
        .iter()
        .map(|d| home.join(d))
        .find(|p| p.is_dir())
        .unwrap_or_else(|| home.join("Téléchargements"))
}

pub fn yt_dlp_path() -> Result<PathBuf> {
    if Command::new("yt-dlp").arg("--version").output().is_ok() {
        return Ok(PathBuf::from("yt-dlp"));
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    for candidate in [
        home.join(".local/bin/yt-dlp"),
        PathBuf::from("/usr/bin/yt-dlp"),
    ] {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    bail!(
        "yt-dlp introuvable — installe-le : `uv tool install yt-dlp` (ou `sudo dnf install yt-dlp`)"
    )
}

pub fn js_runtime() -> Option<String> {
    for rt in ["node", "deno", "bun"] {
        if Command::new(rt).arg("--version").output().is_ok() {
            return Some(rt.to_string());
        }
    }
    None
}

#[derive(Debug, Serialize)]
pub struct Diagnostic {
    pub yt_dlp: Option<String>,
    pub yt_dlp_version: Option<String>,
    pub ffmpeg: bool,
    pub ffmpeg_version: Option<String>,
    pub js_runtime: Option<String>,
    pub out_dir: String,
    pub ok: bool,
    pub hint: Option<String>,
}

pub fn diagnostic() -> Diagnostic {
    let yt = yt_dlp_path().ok();
    let version = yt.as_ref().and_then(|p| {
        Command::new(p)
            .arg("--version")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    });
    let ff = Command::new("ffmpeg").arg("-version").output().ok();
    let ff_version = ff.as_ref().map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .next()
            .unwrap_or("ffmpeg")
            .to_string()
    });
    let runtime = js_runtime();
    let out = default_out_dir();

    let mut hints = Vec::new();
    if yt.is_none() {
        hints.push("yt-dlp manquant : `uv tool install yt-dlp`".to_string());
    }
    if ff_version.is_none() {
        hints.push("ffmpeg manquant : le muxage et la conversion audio échoueront".to_string());
    }
    if runtime.is_none() {
        hints.push("aucun runtime JS : YouTube peut cacher des formats".to_string());
    }

    Diagnostic {
        yt_dlp: yt.map(|p| p.to_string_lossy().into_owned()),
        yt_dlp_version: version,
        ffmpeg: ff_version.is_some(),
        ffmpeg_version: ff_version,
        js_runtime: runtime,
        out_dir: out.to_string_lossy().into_owned(),
        ok: hints.is_empty(),
        hint: (!hints.is_empty()).then(|| hints.join(" · ")),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub percent: f64,
    pub total: Option<String>,
    pub speed: Option<String>,
    pub eta: Option<String>,
}

pub fn parse_progress(line: &str) -> Option<Progress> {
    let rest = line.trim().strip_prefix("[download]")?;
    let (pct, tail) = rest.split_once('%')?;
    let percent: f64 = pct.trim().parse().ok()?;
    let tail = tail.trim();

    let field = |after: &str| {
        tail.find(after)
            .map(|i| {
                tail[i + after.len()..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
            .filter(|s| !s.is_empty())
    };
    let total = tail
        .strip_prefix("of ")
        .and_then(|r| r.split_whitespace().next())
        .map(|s| s.to_string());

    Some(Progress {
        percent,
        total,
        speed: field(" at "),
        eta: field("ETA "),
    })
}

/// Chemin final annoncé par yt-dlp (`Destination:`, `Merging formats into`, `already been downloaded`).
pub fn parse_destination(line: &str) -> Option<PathBuf> {
    let quoted = |s: &str, key: &str| -> Option<PathBuf> {
        let i = s.find(key)? + key.len();
        let rest = &s[i..];
        let start = rest.find('"')? + 1;
        let end = rest[start..].find('"')? + start;
        Some(PathBuf::from(&rest[start..end]))
    };
    if let Some(p) = quoted(line, "Merging formats into ") {
        return Some(p);
    }
    if let Some(i) = line.find(" has already been downloaded") {
        let head = line[..i].trim_start_matches("[download] ").trim();
        if !head.is_empty() {
            return Some(PathBuf::from(head));
        }
    }
    line.split_once("Destination: ")
        .map(|(_, p)| PathBuf::from(p.trim()))
}

/// Erreurs qui valent une nouvelle tentative plus tard (quota, réseau, 5xx).
pub fn is_retryable(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    [
        "429",
        "too many requests",
        "rate limit",
        "rate-limit",
        "http error 5",
        "502",
        "503",
        "504",
        "timed out",
        "timeout",
        "connection reset",
        "closed connection",
        "network is unreachable",
        "temporary failure in name resolution",
        "connection aborted",
        "temporarily unavailable",
        "unable to download webpage",
        "service unavailable",
    ]
    .iter()
    .any(|needle| m.contains(needle))
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum JobEvent {
    Progress(Progress),
    Done { path: Option<PathBuf> },
    Failed { message: String, retryable: bool },
}

#[derive(Debug, Clone, Serialize)]
pub struct JobEventPayload {
    pub id: String,
    pub event: JobEvent,
}

pub struct Job {
    pub id: String,
    pub pid: u32,
}

pub fn new_id() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{:x}-{:x}", now.as_secs(), now.subsec_nanos())
}

/// Lance un téléchargement et pousse chaque événement dans `emit` (depuis des threads).
pub fn start<F>(url: &str, opts: &Options, emit: F) -> Result<Job>
where
    F: Fn(&str, JobEvent) + Send + Sync + 'static,
{
    let exe = yt_dlp_path()?;
    let mut child = Command::new(exe)
        .args(build_args(opts, url))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("lancement de yt-dlp")?;

    let id = new_id();
    let pid = child.id();
    let emit = std::sync::Arc::new(emit);
    let last_path = std::sync::Arc::new(std::sync::Mutex::new(None::<PathBuf>));
    let last_error = std::sync::Arc::new(std::sync::Mutex::new(String::new()));

    let readers: Vec<thread::JoinHandle<()>> = [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|stream| {
        let emit = emit.clone();
        let last_path = last_path.clone();
        let last_error = last_error.clone();
        let id = id.clone();
        thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                if let Some(p) = parse_progress(&line) {
                    emit(&id, JobEvent::Progress(p));
                }
                if let Some(path) = parse_destination(&line) {
                    *last_path.lock().unwrap() = Some(path);
                }
                if line.contains("ERROR:") {
                    *last_error.lock().unwrap() = line.trim().to_string();
                }
            }
        })
    })
    .collect();

    let wait_id = id.clone();
    thread::spawn(move || {
        let status = child.wait();
        for r in readers {
            let _ = r.join();
        }
        let path = last_path.lock().unwrap().take();
        let error = last_error.lock().unwrap().clone();
        let message = |fallback: String| {
            if error.is_empty() {
                fallback
            } else {
                error.clone()
            }
        };
        match status {
            Ok(s) if s.success() => emit(&wait_id, JobEvent::Done { path }),
            Ok(s) => {
                let msg = message(format!("yt-dlp a échoué ({s})"));
                let retryable = is_retryable(&msg);
                emit(
                    &wait_id,
                    JobEvent::Failed {
                        message: msg,
                        retryable,
                    },
                );
            }
            Err(e) => {
                let msg = message(e.to_string());
                let retryable = is_retryable(&msg);
                emit(
                    &wait_id,
                    JobEvent::Failed {
                        message: msg,
                        retryable,
                    },
                );
            }
        }
    });

    Ok(Job { id, pid })
}

/// `shortcut:` kill POSIX uniquement ; sous Windows il faudra `TerminateProcess`.
pub fn cancel(pid: u32) {
    let pid = pid.to_string();
    let _ = Command::new("pkill")
        .args(["-TERM", "-P", pid.as_str()])
        .status();
    let _ = Command::new("kill").args(["-TERM", pid.as_str()]).status();
}

#[derive(Debug, Serialize)]
pub struct Format {
    pub format_id: String,
    pub ext: String,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub filesize: Option<u64>,
    pub format_note: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Probe {
    pub title: Option<String>,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub webpage_url: Option<String>,
    pub is_playlist: bool,
    pub formats: Vec<Format>,
}

#[derive(Debug, Serialize)]
pub struct PlaylistItem {
    pub id: String,
    /// Position 1-based dans la playlist, base de `--playlist-items`.
    pub index: Option<u64>,
    pub title: Option<String>,
    pub duration: Option<f64>,
    pub url: Option<String>,
    pub webpage_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Playlist {
    pub title: Option<String>,
    pub uploader: Option<String>,
    pub entries: Vec<PlaylistItem>,
}

/// Délai maximum d'une analyse : au-delà, une URL de chaîne bloque indéfiniment.
const ANALYSE_TIMEOUT: Duration = Duration::from_secs(45);

fn run_json(args: &[String]) -> Result<serde_json::Value> {
    let exe = yt_dlp_path()?;
    let mut child = Command::new(exe)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("exécution de yt-dlp")?;

    // Les deux flux sont lus en parallèle : un gros JSON remplirait le tube et bloquerait l'enfant.
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let read = |mut s: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(s) = s.as_mut() {
                let _ = s.read_to_end(&mut buf);
            }
            buf
        })
    };
    let out_h = read(stdout.map(|s| Box::new(s) as Box<dyn Read + Send>));
    let err_h = read(stderr.map(|s| Box::new(s) as Box<dyn Read + Send>));

    let deadline = Instant::now() + ANALYSE_TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait().context("attente de yt-dlp")? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "yt-dlp n'a pas répondu en {} s — URL de chaîne ou réseau bloqué ?",
                ANALYSE_TIMEOUT.as_secs()
            );
        }
        thread::sleep(Duration::from_millis(150));
    };

    let stdout = out_h.join().unwrap_or_default();
    let stderr = err_h.join().unwrap_or_default();
    if !status.success() {
        let err = String::from_utf8_lossy(&stderr);
        let line = err
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("échec yt-dlp");
        bail!("{line}");
    }
    serde_json::from_slice(&stdout).context("réponse yt-dlp illisible")
}

pub fn probe(url: &str) -> Result<Probe> {
    // `--playlist-items 1` : sans lui, une URL de playlist fait sortir 39 Mo de JSON
    // (toutes les entrées complètes) et l'analyse dépasse le délai.
    let mut args = vec![
        "-J".to_string(),
        "--no-playlist".into(),
        "--no-warnings".into(),
        "--playlist-items".into(),
        "1".into(),
    ];
    if let Some(rt) = js_runtime() {
        args.extend(["--js-runtimes".to_string(), rt]);
    }
    args.push(url.to_string());

    let mut v = run_json(&args)?;
    let mut is_playlist = false;
    if v.get("_type").and_then(|t| t.as_str()) == Some("playlist") {
        is_playlist = true;
        if let Some(first) = v.get_mut("entries").and_then(|e| e.get_mut(0)) {
            v = first.take();
        }
    }

    let str_of = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    let formats = v
        .get("formats")
        .and_then(|f| f.as_array())
        .map(|arr| {
            arr.iter()
                .map(|f| Format {
                    format_id: f
                        .get("format_id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("?")
                        .to_string(),
                    ext: f
                        .get("ext")
                        .and_then(|x| x.as_str())
                        .unwrap_or("?")
                        .to_string(),
                    height: f.get("height").and_then(|x| x.as_u64()).map(|h| h as u32),
                    fps: f.get("fps").and_then(|x| x.as_f64()),
                    vcodec: f.get("vcodec").and_then(|x| x.as_str()).map(str::to_string),
                    acodec: f.get("acodec").and_then(|x| x.as_str()).map(str::to_string),
                    filesize: f.get("filesize").and_then(|x| x.as_u64()),
                    format_note: f
                        .get("format_note")
                        .and_then(|x| x.as_str())
                        .map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(Probe {
        title: str_of("title"),
        uploader: str_of("uploader").or_else(|| str_of("channel")),
        duration: v.get("duration").and_then(|x| x.as_f64()),
        thumbnail: str_of("thumbnail"),
        webpage_url: str_of("webpage_url"),
        is_playlist,
        formats,
    })
}

/// `--flat-playlist` donne souvent un simple identifiant : on veut une URL lançable par job.
fn item_url(e: &serde_json::Value) -> Option<String> {
    let text = |k: &str| e.get(k).and_then(|x| x.as_str()).map(str::to_string);
    if let Some(w) = text("webpage_url") {
        return Some(w);
    }
    match text("url") {
        Some(u) if u.starts_with("http") => Some(u),
        _ => text("id").map(|id| format!("https://www.youtube.com/watch?v={id}")),
    }
}

pub fn playlist(url: &str) -> Result<Playlist> {
    let mut args = vec![
        "--flat-playlist".to_string(),
        "-J".into(),
        "--no-warnings".into(),
    ];
    if let Some(rt) = js_runtime() {
        args.extend(["--js-runtimes".to_string(), rt]);
    }
    args.push(url.to_string());

    let v = run_json(&args)?;
    let entries = v
        .get("entries")
        .and_then(|e| e.as_array())
        .map(|arr| {
            // `--flat-playlist` n'expose pas toujours `playlist_index` : le rang sert alors d'index.
            arr.iter()
                .enumerate()
                .map(|(pos, e)| PlaylistItem {
                    id: e
                        .get("id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("?")
                        .to_string(),
                    index: e
                        .get("playlist_index")
                        .and_then(|x| x.as_u64())
                        .or(Some(pos as u64 + 1)),
                    title: e.get("title").and_then(|x| x.as_str()).map(str::to_string),
                    duration: e.get("duration").and_then(|x| x.as_f64()),
                    url: item_url(e),
                    webpage_url: e
                        .get("webpage_url")
                        .and_then(|x| x.as_str())
                        .map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(Playlist {
        title: v.get("title").and_then(|x| x.as_str()).map(str::to_string),
        uploader: v
            .get("uploader")
            .and_then(|x| x.as_str())
            .map(str::to_string),
        entries,
    })
}

pub fn parent_dir(path: &Path) -> PathBuf {
    path.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(default_out_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_selector_prefers_h264_aac() {
        let sel = video_selector("best").unwrap();
        assert!(sel.contains(COMPAT), "{sel}");
        assert!(sel.starts_with("bv*"));
    }

    #[test]
    fn playlist_items_are_passed_through() {
        let opts = Options {
            playlist_items: Some(" 1-3,7 ".into()),
            ..Default::default()
        };
        let args = build_args(&opts, "https://example.com/list");
        let i = args
            .iter()
            .position(|a| a == "--playlist-items")
            .expect("--playlist-items absent");
        assert_eq!(args[i + 1], "1-3,7");
    }

    #[test]
    fn playlist_items_get_an_absolute_url() {
        let v: serde_json::Value =
            serde_json::from_str(r#"{"id":"abc123","url":"abc123"}"#).unwrap();
        assert_eq!(
            item_url(&v).as_deref(),
            Some("https://www.youtube.com/watch?v=abc123")
        );
        let v: serde_json::Value =
            serde_json::from_str(r#"{"id":"x","url":"https://vimeo.com/1"}"#).unwrap();
        assert_eq!(item_url(&v).as_deref(), Some("https://vimeo.com/1"));
    }

    #[test]
    fn chapters_are_split_into_separate_files() {
        let opts = Options {
            split_chapters: true,
            ..Default::default()
        };
        let args = build_args(&opts, "https://example.com/v");
        assert!(args.iter().any(|a| a == "--split-chapters"));
        let i = args.iter().position(|a| a == "-o").expect("-o absent");
        assert_eq!(args[i + 1], "chapter:%(title)s.%(ext)s");
    }

    #[test]
    fn sponsorblock_and_retries_are_wired() {
        let opts = Options {
            sponsorblock: Some("remove".into()),
            slow_mode: true,
            ..Default::default()
        };
        let args = build_args(&opts, "https://example.com/v");
        let i = args
            .iter()
            .position(|a| a == "--sponsorblock-remove")
            .expect("sponsorblock absent");
        assert!(args[i + 1].contains("sponsor"));
        assert!(args.iter().any(|a| a == "--sleep-requests"));
        assert!(args.iter().any(|a| a == "--retry-sleep"));
    }

    #[test]
    fn rate_limit_errors_are_retryable() {
        assert!(is_retryable("ERROR: HTTP Error 429: Too Many Requests"));
        assert!(is_retryable(
            "ERROR: Unable to download webpage: HTTP Error 503"
        ));
        assert!(!is_retryable("ERROR: Video unavailable"));
        assert!(is_retryable(
            "ERROR: [generic] 503: Unable to download webpage: Remote end closed connection without response"
        ));
    }

    #[test]
    fn output_dir_falls_back_to_downloads() {
        let args = build_args(&Options::default(), "https://example.com/v");
        let i = args.iter().position(|a| a == "-P").expect("-P absent");
        assert_eq!(args[i + 1], default_out_dir().to_string_lossy());
    }

    #[test]
    fn height_selector_is_bounded() {
        assert!(video_selector("720").unwrap().contains("[height<=720]"));
        assert!(video_selector("99999").is_none());
        assert_eq!(video_selector("137+140").as_deref(), None);
    }

    #[test]
    fn audio_mode_drops_video_selector() {
        let opts = Options {
            audio: Some("mp3".into()),
            ..Default::default()
        };
        let args = build_args(&opts, "https://example.com/v");
        assert!(args.windows(2).any(|w| w == ["-x", "--audio-format"]));
        assert!(!args.contains(&"-f".to_string()));
    }

    #[test]
    fn french_is_the_default_language() {
        let args = build_args(&Options::default(), "https://example.com/v");
        assert!(args.contains(&"youtube:lang=fr".to_string()));
        assert!(args.contains(&"lang:fr".to_string()));
        assert!(
            args.contains(&"fr".to_string()),
            "sous-titres fr par défaut"
        );
    }

    #[test]
    fn progress_line_is_parsed() {
        let p = parse_progress("[download]  45.3% of  25.11MiB at    1.23MiB/s ETA 00:12").unwrap();
        assert_eq!(p.percent, 45.3);
        assert_eq!(p.total.as_deref(), Some("25.11MiB"));
        assert_eq!(p.speed.as_deref(), Some("1.23MiB/s"));
        assert_eq!(p.eta.as_deref(), Some("00:12"));
        assert!(parse_progress("[youtube] Downloading webpage").is_none());
    }

    #[test]
    fn destination_lines_are_recognised() {
        assert_eq!(
            parse_destination(r#"[Merger] Merging formats into "/tmp/a.mp4""#).unwrap(),
            PathBuf::from("/tmp/a.mp4")
        );
        assert_eq!(
            parse_destination("[download] Destination: /tmp/a.f137.mp4").unwrap(),
            PathBuf::from("/tmp/a.f137.mp4")
        );
        assert!(parse_destination("[download]  10% of 1MiB").is_none());
    }

    #[test]
    fn ids_are_unique() {
        assert_ne!(new_id(), new_id());
    }
}
