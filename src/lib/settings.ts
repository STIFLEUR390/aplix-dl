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
  cookies: ''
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
