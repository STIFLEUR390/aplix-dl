# vdl — téléchargeur de vidéos, en Rust

Clone fonctionnel de **4K Video Downloader+** : URL → fichier au bon format,
playlist complète, audio seul, sous-titres, miniature.

```sh
vdl https://youtu.be/XXXX                      # meilleure qualité, mp4 (h264+aac)
vdl -f 1080 https://youtu.be/XXXX              # 1080p max
vdl -a https://youtu.be/XXXX                   # mp3
vdl -a=flac -o ~/Musique https://youtu.be/XXXX # audio seul en flac
vdl -s=fr,en -t https://youtu.be/XXXX          # sous-titres + miniature
vdl -l https://youtu.be/XXXX                   # formats disponibles
vdl --doctor                                   # vérifie yt-dlp / ffmpeg
```

## Pourquoi ce n'est pas un portage

L'original (`/usr/lib/4kvideodownloaderplus/4kvideodownloaderplus-bin`) :

| Constat | Preuve |
| --- | --- |
| Binaire C++/Qt6 de 150 Mo, sources fermées | `file` + `strings` |
| Aucune unité portable par rust-anything | `rust-anything analyze` → 0 source, 0 unité (C++ non supporté) |
| Aucune API réutilisable | REA `inspect_native_exports` → 74 exports, tous `std::`/`QMeta*` |
| Extracteurs maison (YouTube, TikTok, Vimeo) + ffmpeg lié statiquement | chaînes `youtube.com`, `vimeo.com`, `tiktok.com`, `libavcodec.so.58` |

Réécrire les extracteurs YouTube en Rust est un projet de recherche permanent
(le déchiffrement casse tous les mois) ; 4K Video Downloader lui-même réécrit
les siens à chaque version. Ce projet garde donc le **produit** en Rust et
délègue l'**extraction** à yt-dlp (même rôle que son moteur interne) et le
**muxage** à ffmpeg.

## Dépendances

- `yt-dlp` (installé via `uv tool install yt-dlp`)
- `ffmpeg` (mux vidéo+audio, conversion mp3)
- un runtime JS (`node`, `deno` ou `bun`) : détecté et passé à yt-dlp, sinon
  YouTube perd des formats

## Construit avec

`cargo build --release` → `target/release/vdl` (~780 Ko). Tests : `cargo test`.
