<img src="app-icon.png" width="88" align="right" alt="" />

# Aplix Downloader

Téléchargeur de vidéos pour le bureau : vidéos seules, playlists entières ou listes de liens, avec le **français par défaut** (métadonnées, piste audio préférée, sous-titres `fr`).

Interface Tauri 2 + Vue 3 + Nuxt UI ; le moteur Rust (`src-tauri/src/engine.rs`) délègue l'extraction à `yt-dlp` et le muxage à `ffmpeg`. C'est le même code qui construit les arguments, analyse la progression et gère l'annulation.

## Installation

Paquets prêts à l'emploi dans les [releases](https://github.com/STIFLEUR390/aplix-dl/releases) (deb, rpm, AppImage) :

```bash
sudo apt install ./Aplix.Downloader_*_amd64.deb   # Debian / Ubuntu
sudo dnf install ./Aplix.Downloader-*.x86_64.rpm  # Fedora
```

Une étiquette `v*` poussée déclenche `.github/workflows/release.yml` : build sur `ubuntu-22.04`, puis publication des trois paquets avec `tauri-apps/tauri-action`.

## Prérequis

| Outil | Rôle | Installation |
|-------|------|--------------|
| `yt-dlp` | extraction | `uv tool install yt-dlp` ou `sudo dnf install yt-dlp` |
| `ffmpeg` | muxage, extraction audio | paquet système |
| `node` / `deno` / `bun` | résolution des challenges JS de YouTube | déjà présent |

L'onglet **Réglages** affiche l'état de ces dépendances (bouton *Revérifier*).

## Développement

```bash
bun install
bun run tauri dev
```

## Build

```bash
bun run tauri build      # paquets deb / AppImage dans src-tauri/target/release/bundle
```

Le build de release signe les artefacts de mise à jour : il faut
`TAURI_SIGNING_PRIVATE_KEY` (contenu de `~/.tauri/aplix-dl.key`, ou son chemin)
dans l'environnement, sinon `createUpdaterArtifacts` échoue.

## Tests

```bash
cd src-tauri && cargo test
bunx vue-tsc --noEmit
```

## Outillage agent (dev uniquement)

Le plugin `tauri-plugin-mcp-bridge` est enregistré sous `#[cfg(debug_assertions)]` : il ouvre un serveur WebSocket sur `0.0.0.0:9223` pour piloter l'app (captures, clics, IPC) via le serveur MCP `@hypothesi/tauri-mcp-server`. Il n'existe pas dans les builds release. `withGlobalTauri` est activé pour que la passerelle puisse parler au webview.

## Ce que fait le moteur

- sélecteur de format privilégiant H.264 + AAC (`[vcodec^=avc1]+ba[acodec^=mp4a]`) pour un MP4 lisible partout ;
- `--extractor-args youtube:lang=fr` + `-S lang:fr` quand une langue est configurée ;
- sous-titres `--write-subs --sub-langs … --convert-subs srt`, miniature optionnelle ;
- plusieurs URLs à la fois (une par ligne), chaque téléchargement est un job indépendant, annulable ;
- playlist : liste des vidéos (`--flat-playlist`), sélection à la carte (tout, rien, cases à cocher) ; chaque vidéo cochée devient **son propre job** (progression, annulation et reprise indépendantes) ;
- recherche par le sens du titre dans une playlist : le modèle d'embeddings `potion-base-2M` (MIT) est embarqué dans le binaire (`src-tauri/src/semantic.rs`, ~7,9 Mo de fichiers, ~1,8 Mo en mémoire après quantification int8, téléchargé une fois au premier build) ; « asmr pour dormir » retrouve la vidéo ASMR d'une playlist anglophone ;
- analyse bornée : `--playlist-items 1` sur la sonde (sans ça, une URL de chaîne sortait 39 Mo de JSON et bloquait) et coupure à 45 s avec message d'erreur visible ;
- repli sur `~/Téléchargements` quand aucun dossier n'est choisi ;
- SponsorBlock intégré (`--sponsorblock-mark` / `--sponsorblock-remove`), chapitres incrustés (`--embed-chapters`) ou découpés en fichiers (`--split-chapters`) ;
- reprises côté yt-dlp : `--retries 10 --fragment-retries 10 --extractor-retries 3 --retry-sleep linear=5:60`, plus `--sleep-requests 2` en mode prudent.

## Mises à jour

L'app vérifie elle-même les nouvelles versions (Réglages → Application) via
`tauri-plugin-updater` :

- endpoint : `https://github.com/STIFLEUR390/aplix-dl/releases/latest/download/latest.json`,
- clé publique dans `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`), la
  privée reste hors du dépôt (`~/.tauri/aplix-dl.key`, secret CI
  `TAURI_SIGNING_PRIVATE_KEY`),
- les `.sig` et le `latest.json` sont produits par `tauri-action` (`uploadUpdaterJson: true`).

Un binaire dont la clé publique ne correspond plus n'accepte aucune mise à jour :
conserver la clé privée, sinon il faut réinstaller à la main.

## Suivi d'erreurs

`tauri-plugin-sentry` est branché sur un collecteur Rustrak auto-hébergé
(`https://rustrak-api.applix.fr`), avec le DSN dans `src-tauri/src/lib.rs`.
Les événements sont automatiquement transformés en issues GitHub côté collecteur.

- Les erreurs du webview passent par le backend Rust : elles portent le contexte
  app/runtime/webview et les breadcrumbs des deux côtés (`event.process` vaut
  `rust`, `webview` ou `rust` + panic/minidump).
- Les panics Rust et les crashes natifs (minidump, processus rapporteur séparé)
  sont capturés aussi.
- L'environnement est tagué `development` ou `production` selon le build, pour
  trier le bruit de développement dans le collecteur.
- Côté webview, `@sentry/vue` (`src/lib/sentry.ts`) apporte la capture des erreurs
  de rendu Vue et de son router. L'injection automatique du plugin Tauri est
  désactivée (`JavaScriptOptions::no_injection`) : une seule init JS, mais qui
  réutilise le transport du plugin, donc les événements passent toujours par Rust.
  Session Replay et le widget de retour sont volontairement désactivés (l'app
  affiche des URLs et des chemins locaux).

## File d'attente

- N téléchargements simultanés (1 à 6, réglable) ; les autres attendent un créneau.
- Un job qui échoue sur un refus temporaire (HTTP 429, 5xx, réseau) est **remis en attente** et relancé après un délai réglable (5 min par défaut), `2` fois par défaut. Un échec définitif (vidéo indisponible, URL non supportée) reste en erreur avec un bouton *Réessayer*.
- La classification « réessayable » est dans le moteur Rust (`engine::is_retryable`), pas dans l'UI.
- Une notification système signale la fin d'un téléchargement (`tauri-plugin-notification`).
- Le modèle d'embeddings ne sert **pas** à décider des reprises : mesuré sur 22 messages d'erreur réels, il ne sépare pas « 429 Too Many Requests » de « private video » (moins de 0,1 de marge, classement instable selon la formulation). Les règles déterministes restent seules juges.
