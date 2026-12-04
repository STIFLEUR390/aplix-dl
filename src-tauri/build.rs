use std::path::Path;

/// Le modèle d'embeddings est embarqué dans le binaire : récupéré une fois au
/// premier build (7,8 Mo) puis gardé dans `assets/`, ignoré par git.
const FILES: [&str; 3] = ["model.safetensors", "tokenizer.json", "config.json"];
const BASE: &str = "https://huggingface.co/minishlab/potion-base-2M/resolve/main";
const DIR: &str = "assets/potion-base-2M";

fn main() {
    let dir = Path::new(DIR);
    std::fs::create_dir_all(dir).expect("création du dossier assets");
    println!("cargo:rerun-if-changed=build.rs");
    for file in FILES {
        let dest = dir.join(file);
        if dest.exists() {
            continue;
        }
        let url = format!("{BASE}/{file}");
        let done = std::process::Command::new("curl")
            .args(["-fsSL", "--retry", "3", "-o"])
            .arg(&dest)
            .arg(&url)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !done {
            panic!(
                "téléchargement de {url} impossible : le réseau est requis au premier build. \
                 Sinon place {file} dans {DIR}/"
            );
        }
    }
    tauri_build::build()
}
