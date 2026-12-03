import { reactive, watch } from 'vue'

const KEY = 'aplix-dl.settings'

/** Réglages persistés dans la webview ; chaque téléchargement reçoit une copie complète. */
export const settings = reactive({
  outDir: '',
  quality: 'best',
  audioFormat: 'mp3',
  subs: 'fr',
  lang: 'fr',
  thumb: false,
  cookies: '',
  /** Téléchargements simultanés. */
  maxParallel: 2,
  /** Minutes avant de retenter une erreur de quota. */
  retryDelay: 5,
  /** Nombre de reprises automatiques d'un téléchargement en échec. */
  maxRetries: 2,
  /** SponsorBlock : `off`, `mark` ou `remove`. */
  sponsorblock: 'off',
  embedChapters: false,
  /** Espace les requêtes pour éviter les HTTP 429. */
  slowMode: false
})

const saved = localStorage.getItem(KEY)
if (saved) {
  try {
    Object.assign(settings, JSON.parse(saved))
  } catch {
    localStorage.removeItem(KEY)
  }
}

watch(settings, () => localStorage.setItem(KEY, JSON.stringify(settings)), { deep: true })
