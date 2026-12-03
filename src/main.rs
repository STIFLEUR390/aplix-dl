//! vdl — téléchargeur de vidéos en ligne.
//!
//! Clone Rust de 4K Video Downloader+ : même travail (URL → fichier au bon
//! format, playlist, sous-titres, audio seul), mais l'extraction est déléguée à
//! yt-dlp et le muxage à ffmpeg. Réécrire les extracteurs YouTube/TikTok en Rust
//! serait un projet de recherche, pas un portage : voir README.

use anyhow::{Context, Result, bail};
use clap::Parser;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const AUDIO_FORMATS: [&str; 7] = ["mp3", "m4a", "opus", "flac", "vorbis", "wav", "best"];

#[derive(Parser, Debug)]
#[command(
    name = "vdl",
    version,
    about = "Télécharge une vidéo ou une playlist, à la qualité choisie",
    after_help = "Exemples:\n  vdl https://youtu.be/XXXX\n  vdl -f 1080 -a https://youtu.be/XXXX\n  vdl -a=flac https://youtu.be/XXXX\n  vdl -s=fr,en -t -o ~/Vidéos https://youtu.be/XXXX"
)]
struct Cli {
    /// URL(s) de la vidéo ou de la playlist
    urls: Vec<String>,

    /// 2160, 1440, 1080, 720, 480, 360, best, worst — ou un sélecteur yt-dlp brut (ex: 137+140)
    #[arg(short = 'f', long, default_value = "best", value_name = "QUALITÉ")]
    quality: String,

    /// Audio seul : mp3 (défaut), m4a, opus, flac, vorbis, wav, best
    #[arg(
        short = 'a',
        long,
        value_name = "FORMAT",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "mp3"
    )]
    audio: Option<String>,

    /// Sous-titres, langues séparées par des virgules (défaut: fr,en)
    #[arg(
        short = 's',
        long,
        value_name = "LANGUES",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "fr,en"
    )]
    subs: Option<String>,

    /// Enregistrer aussi la miniature
    #[arg(short = 't', long)]
    thumb: bool,

    /// Dossier de destination (défaut: ~/Téléchargements ou ~/Downloads)
    #[arg(short = 'o', long, value_name = "DOSSIER")]
    out: Option<PathBuf>,

    /// Modèle de nom de fichier yt-dlp (défaut: %(title)s.%(ext)s)
    #[arg(long, default_value = "%(title)s.%(ext)s", value_name = "MODÈLE")]
    name: String,

    /// Ne télécharger que l'élément de l'URL, pas la playlist entière
    #[arg(long)]
    no_playlist: bool,

    /// Fichier de cookies (vidéos privées, âge, région)
    #[arg(long, value_name = "FICHIER")]
    cookies: Option<PathBuf>,

    /// Lister les formats disponibles et sortir
    #[arg(short = 'l', long)]
    list: bool,

    /// Vérifier yt-dlp et ffmpeg puis sortir
    #[arg(long)]
    doctor: bool,

    /// Sortie minimale
    #[arg(short = 'q', long)]
    quiet: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("vdl: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli) -> Result<ExitCode> {
    let ytdlp = find_ytdlp()?;

    if cli.doctor {
        return Ok(doctor(&ytdlp, cli));
    }

    let audio = match cli.audio.as_deref() {
        Some(fmt) if !AUDIO_FORMATS.contains(&fmt.to_lowercase().as_str()) => {
            bail!(
                "format audio inconnu « {fmt} » (attendu: {})",
                AUDIO_FORMATS.join(", ")
            )
        }
        other => other,
    };
    let out_dir = match &cli.out {
        Some(dir) => dir.clone(),
        None => default_out_dir()?,
    };
    std::fs::create_dir_all(&out_dir)
        .with_context(|| format!("impossible de créer {}", out_dir.display()))?;

    if let Some(bad) = cli.urls.iter().find(|u| !u.starts_with("http")) {
        bail!(
            "« {bad} » n'est pas une URL (les options à valeur facultative s'écrivent -a=mp3, -s=fr,en)"
        );
    }
    if cli.urls.is_empty() {
        bail!("aucune URL. Exemple: vdl https://youtu.be/XXXX  (vdl --help)");
    }

    let mut failures = 0;
    for url in &cli.urls {
        let args = build_args(cli, audio, &out_dir, url);
        if !cli.quiet {
            eprintln!("→ {url}");
        }
        let status = Command::new(&ytdlp)
            .args(&args)
            .status()
            .with_context(|| format!("échec du lancement de {}", ytdlp.display()))?;
        if !status.success() {
            failures += 1;
            eprintln!(
                "vdl: échec pour {url} (code {})",
                status.code().unwrap_or(-1)
            );
        }
    }

    Ok(if failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Arguments yt-dlp pour une URL. Pure, donc testable.
fn build_args(cli: &Cli, audio: Option<&str>, out_dir: &Path, url: &str) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut push = |s: &str| a.push(s.to_string());

    // yt-dlp a besoin d'un runtime JS pour déchiffrer YouTube (EJS) ; sans lui des formats disparaissent.
    if let Some(rt) = detect_js_runtime() {
        push("--js-runtimes");
        push(rt);
    }

    if cli.list {
        push("-F");
        push(url);
        return a;
    }

    if let Some(fmt) = audio {
        push("-f");
        push("ba/b");
        push("-x");
        push("--audio-format");
        push(fmt);
    } else {
        push("-f");
        match video_selector(&cli.quality) {
            Some(sel) => push(&sel),
            None => push(&cli.quality),
        }
        push("--merge-output-format");
        push("mp4");
    }

    push("--no-overwrites");
    push("--concurrent-fragments");
    push("4");
    push("--newline");

    if cli.no_playlist {
        push("--no-playlist");
    }
    if let Some(langs) = &cli.subs {
        push("--write-subs");
        push("--sub-langs");
        push(langs);
        push("--convert-subs");
        push("srt");
    }
    if cli.thumb {
        push("--write-thumbnail");
        push("--convert-thumbnails");
        push("jpg");
    }
    if let Some(cookies) = &cli.cookies {
        push("--cookies");
        push(&cookies.to_string_lossy());
    }
    if cli.quiet {
        push("-q");
        push("--no-warnings");
    }

    push("-o");
    push(&format!("{}/{}", out_dir.display(), cli.name));
    push(url);
    a
}

/// Traduit une qualité lisible en sélecteur de format yt-dlp.
/// H.264 + AAC d'abord (lisible partout), puis repli sur le meilleur disponible.
/// `None` = ce n'est pas une qualité connue, on la passe telle quelle.
fn video_selector(quality: &str) -> Option<String> {
    const COMPAT: &str = "[vcodec^=avc1]+ba[acodec^=mp4a]";
    let q = quality.trim().to_lowercase();
    match q.as_str() {
        "best" => Some(format!("bv*{COMPAT}/bv*+ba/b")),
        "worst" => Some("wv*+wa/w".into()),
        _ => {
            let h: u32 = q.trim_end_matches('p').parse().ok()?;
            if !(144..=4320).contains(&h) {
                return None;
            }
            Some(format!(
                "bv*[height<={h}]{COMPAT}/bv*[height<={h}]+ba/b[height<={h}]"
            ))
        }
    }
}

fn default_out_dir() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME non défini")?;
    let home = PathBuf::from(home);
    for candidate in ["Téléchargements", "Downloads", "Téléchargement"] {
        let dir = home.join(candidate);
        if dir.is_dir() {
            return Ok(dir);
        }
    }
    Ok(home)
}

/// yt-dlp a besoin d'un runtime JS pour déchiffrer YouTube (EJS) ; sans lui des formats disparaissent.
fn detect_js_runtime() -> Option<&'static str> {
    ["node", "deno", "bun"].into_iter().find(|rt| {
        Command::new(rt)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// yt-dlp dans le PATH, sinon l'installation utilisateur d'uv/pip.
fn find_ytdlp() -> Result<PathBuf> {
    let mut candidates = vec![PathBuf::from("yt-dlp")];
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".local/bin/yt-dlp"));
    }
    for bin in &candidates {
        if Command::new(bin)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Ok(bin.clone());
        }
    }
    bail!("yt-dlp introuvable. Installe-le: uv tool install yt-dlp  (ou: pipx install yt-dlp)")
}

fn doctor(ytdlp: &Path, cli: &Cli) -> ExitCode {
    let version = Command::new(ytdlp)
        .arg("--version")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    println!("yt-dlp   : {} ({})", version, ytdlp.display());

    let ffmpeg = Command::new("ffmpeg").arg("-version").output();
    match ffmpeg {
        Ok(o) if o.status.success() => {
            let first = String::from_utf8_lossy(&o.stdout);
            println!("ffmpeg   : {}", first.lines().next().unwrap_or("présent"));
        }
        _ => {
            println!("ffmpeg   : MANQUANT — le muxage vidéo+audio et la conversion mp3 échoueront")
        }
    }

    let out = cli.out.clone().or_else(|| default_out_dir().ok());
    println!("sortie   : {}", out.unwrap_or_default().display());
    println!("qualité  : {}", cli.quality);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_maps_to_height_cap() {
        assert_eq!(
            video_selector("1080").unwrap(),
            "bv*[height<=1080][vcodec^=avc1]+ba[acodec^=mp4a]/bv*[height<=1080]+ba/b[height<=1080]"
        );
        assert_eq!(
            video_selector("2160p").unwrap(),
            "bv*[height<=2160][vcodec^=avc1]+ba[acodec^=mp4a]/bv*[height<=2160]+ba/b[height<=2160]"
        );
        assert_eq!(
            video_selector("BEST").unwrap(),
            "bv*[vcodec^=avc1]+ba[acodec^=mp4a]/bv*+ba/b"
        );
    }

    #[test]
    fn unknown_quality_is_passed_through() {
        assert!(video_selector("137+140").is_none());
        assert!(video_selector("9999").is_none());
    }

    #[test]
    fn audio_only_uses_extract_audio() {
        let cli = Cli::parse_from(["vdl", "-a", "mp3", "https://x"]);
        let args = build_args(&cli, Some("mp3"), Path::new("/tmp"), "https://x");
        assert!(args.windows(2).any(|w| w == ["-x", "--audio-format"]));
        assert!(!args.iter().any(|a| a == "--merge-output-format"));
        assert_eq!(args.last().unwrap(), "https://x");
    }

    #[test]
    fn list_mode_only_asks_for_formats() {
        let cli = Cli::parse_from(["vdl", "-l", "https://x"]);
        let args = build_args(&cli, None, Path::new("/tmp"), "https://x");
        assert!(args.ends_with(&["-F".to_string(), "https://x".to_string()]));
    }

    #[test]
    fn audio_flag_defaults_to_mp3_without_eating_the_url() {
        let cli = Cli::parse_from(["vdl", "-a", "https://x"]);
        assert_eq!(cli.audio.as_deref(), Some("mp3"));
        assert_eq!(cli.urls, ["https://x"]);

        let cli = Cli::parse_from(["vdl", "-a=flac", "https://x"]);
        assert_eq!(cli.audio.as_deref(), Some("flac"));
        assert_eq!(cli.urls, ["https://x"]);
    }
}
