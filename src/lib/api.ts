import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

export interface Options {
  quality: string
  audio: string | null
  subs: string | null
  lang: string | null
  thumb: boolean
  out_dir: string | null
  name: string
  no_playlist: boolean
  split_chapters: boolean
  embed_chapters: boolean
  sponsorblock: string | null
  slow_mode: boolean
  playlist_items: string | null
  cookies: string | null
}

export interface Progress {
  percent: number
  total: string | null
  speed: string | null
  eta: string | null
}

export type JobEvent =
  | ({ type: 'progress' } & Progress)
  | { type: 'done'; path: string | null }
  | { type: 'failed'; message: string; retryable: boolean }

export interface Diagnostic {
  yt_dlp: string | null
  yt_dlp_version: string | null
  ffmpeg: boolean
  ffmpeg_version: string | null
  js_runtime: string | null
  out_dir: string
  ok: boolean
  hint: string | null
}

export interface Format {
  format_id: string
  ext: string
  height: number | null
  fps: number | null
  vcodec: string | null
  acodec: string | null
  filesize: number | null
  format_note: string | null
}

export interface Probe {
  title: string | null
  uploader: string | null
  duration: number | null
  thumbnail: string | null
  webpage_url: string | null
  is_playlist: boolean
  formats: Format[]
}

export interface PlaylistItem {
  id: string
  index: number | null
  title: string | null
  duration: number | null
  url: string | null
  webpage_url: string | null
}

export interface Playlist {
  title: string | null
  uploader: string | null
  entries: PlaylistItem[]
}

export const diagnose = () => invoke<Diagnostic>('diagnose')
export const probe = (url: string) => invoke<Probe>('probe', { url })
export const playlist = (url: string) => invoke<Playlist>('playlist', { url })
/** Positions (index dans `titles`) des titres qui correspondent à la recherche. */
export const filterPlaylist = (query: string, titles: string[]) =>
  invoke<number[]>('filter_playlist', { query, titles })
export const download = (url: string, opts: Options) => invoke<string>('download', { url, opts })
export const cancel = (id: string) => invoke<void>('cancel', { id })
export const reveal = (path: string) => invoke<void>('reveal', { path })

export function onJob(cb: (id: string, event: JobEvent) => void): Promise<UnlistenFn> {
  return listen<{ id: string; event: JobEvent }>('job', (e) => cb(e.payload.id, e.payload.event))
}

/** `1:02:03` / `4:05` à partir d'une durée en secondes. */
export function formatDuration(seconds: number | null | undefined): string {
  if (!seconds || seconds < 0) return ''
  const s = Math.round(seconds)
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const r = s % 60
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}` : `${m}:${String(r).padStart(2, '0')}`
}
