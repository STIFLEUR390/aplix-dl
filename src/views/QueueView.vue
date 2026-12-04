<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { writeText } from '@tauri-apps/plugin-clipboard-manager'
import { isPermissionGranted, requestPermission, sendNotification } from '@tauri-apps/plugin-notification'
import { cancel, download, filterPlaylist, formatDuration, onJob, playlist, probe, reveal, type JobEvent, type Options, type Probe } from '../lib/api'
import { useToast } from '@nuxt/ui/composables'
import { settings } from '../lib/settings'

interface Job {
  /** Identifiant local, stable avant même le lancement de yt-dlp. */
  cid: string
  /** Identifiant yt-dlp, vide tant que le job est en attente. */
  id: string
  url: string
  title: string
  opts: Options
  percent: number
  total: string | null
  speed: string | null
  eta: string | null
  status: 'pending' | 'running' | 'done' | 'error' | 'cancelled'
  path: string | null
  message: string
  /** Reprises déjà tentées. */
  attempts: number
  /** Horodatage de la prochaine tentative automatique. */
  retryAt: number | null
}

const urls = ref('')
const mode = ref<'video' | 'audio'>('video')
const thumb = ref(settings.thumb)
const chapters = ref(false)
const allPlaylist = ref(true)
const preview = ref<Probe | null>(null)
const jobs = ref<Job[]>([])
const busy = ref(false)
const toast = useToast()

// Sélection des vidéos d'une playlist (index 1-based de yt-dlp).
interface Item {
  index: number
  title: string
  duration: number | null
  url: string
}
const items = ref<Item[]>([])
const picked = ref<Record<number, boolean>>({})
/** Recherche sémantique dans les titres ; `hidden` vide = aucune ligne masquée. */
const query = ref('')
const hidden = ref<number[]>([])
const visible = computed(() =>
  hidden.value.length ? items.value.filter((i) => !hidden.value.includes(i.index)) : items.value
)
const listing = ref(false)
const looking = ref(false)
const pickedCount = computed(() => items.value.filter((i) => picked.value[i.index]).length)
/** Sélection parmi les lignes affichées, quand une recherche masque le reste. */
const visiblePicked = computed(() => visible.value.filter((i) => picked.value[i.index]).length)

// Computed inscriptibles : les réglages restent partagés et typés dans le template.
const quality = computed({ get: () => settings.quality, set: (v) => (settings.quality = String(v)) })
const subs = computed({ get: () => settings.subs, set: (v) => (settings.subs = String(v)) })
const audioFormat = computed({ get: () => settings.audioFormat, set: (v) => (settings.audioFormat = String(v)) })

const qualities = [
  { label: 'Meilleure (H.264 / AAC)', value: 'best' },
  { label: '2160p — 4K', value: '2160' },
  { label: '1440p', value: '1440' },
  { label: '1080p', value: '1080' },
  { label: '720p', value: '720' },
  { label: '480p', value: '480' },
  { label: '360p', value: '360' }
]
const audioFormats = ['mp3', 'm4a', 'opus', 'flac', 'wav']

const running = computed(() => jobs.value.filter((j) => j.status === 'running').length)
const pending = computed(() => jobs.value.filter((j) => j.status === 'pending').length)
const finished = computed(() => jobs.value.some((j) => j.status !== 'running' && j.status !== 'pending'))

let unlisten: (() => void) | undefined
let timer: ReturnType<typeof setInterval> | undefined
onMounted(async () => {
  unlisten = await onJob(apply)
  timer = setInterval(pump, 5000)
})
onUnmounted(() => {
  unlisten?.()
  if (timer) clearInterval(timer)
})

// File d'attente : `maxParallel` jobs lancés, les autres attendent leur tour ou leur reprise.
function pendingLabel(job: Job): string {
  if (!job.retryAt) return 'en attente d’un créneau'
  const minutes = Math.max(1, Math.ceil((job.retryAt - Date.now()) / 60000))
  return `nouvelle tentative dans ${minutes} min (${job.attempts}/${settings.maxRetries})`
}

function pump() {
  const now = Date.now()
  for (const job of [...jobs.value].reverse()) {
    if (job.status !== 'pending') continue
    if (job.retryAt && job.retryAt > now) continue
    if (running.value >= Math.max(1, Number(settings.maxParallel) || 1)) return
    void startJob(job)
  }
}

async function startJob(job: Job) {
  job.status = 'running'
  job.message = ''
  job.percent = 0
  job.retryAt = null
  job.attempts += 1
  try {
    job.id = await download(job.url, job.opts)
  } catch (e) {
    job.status = 'error'
    job.message = String(e)
  }
}

function apply(id: string, event: JobEvent) {
  const job = jobs.value.find((j) => j.id === id)
  if (!job) return
  if (event.type === 'progress') {
    job.percent = event.percent
    job.total = event.total
    job.speed = event.speed
    job.eta = event.eta
  } else if (event.type === 'done') {
    job.status = 'done'
    job.percent = 100
    job.path = event.path
    void notify(`Terminé : ${job.title}`)
    pump()
  } else {
    if (job.status === 'cancelled') return // le SIGTERM de l'annulation n'est pas une erreur
    job.message = event.message
    if (event.retryable && job.attempts <= Number(settings.maxRetries)) {
      job.status = 'pending'
      job.retryAt = Date.now() + Math.max(1, Number(settings.retryDelay) || 1) * 60_000
      toast.add({
        title: 'Nouvelle tentative programmée',
        description: `${job.title} — quota ou réseau, reprise dans ${settings.retryDelay} min`,
        color: 'warning'
      })
    } else {
      job.status = 'error'
      void notify(`Échec : ${job.title}`)
    }
    pump()
  }
}

async function notify(body: string) {
  try {
    let granted = await isPermissionGranted()
    if (!granted) granted = (await requestPermission()) === 'granted'
    if (granted) sendNotification({ title: 'Aplix Downloader', body })
  } catch {
    /* notifications indisponibles : sans conséquence */
  }
}

async function stop(key: string) {
  const job = jobs.value.find((j) => (j.id && j.id === key) || j.cid === key)
  if (!job) return
  job.status = 'cancelled'
  job.message = 'annulé'
  job.retryAt = null
  if (job.id) await cancel(job.id)
  pump()
}

/** Relance manuelle : le compteur de reprises est remis à zéro. */
function retry(cid: string) {
  const job = jobs.value.find((j) => j.cid === cid)
  if (!job) return
  job.status = 'pending'
  job.message = ''
  job.attempts = 0
  job.retryAt = null
  job.percent = 0
  pump()
}

function clearFinished() {
  jobs.value = jobs.value.filter((j) => j.status === 'running' || j.status === 'pending')
}

function links(): string[] {
  return urls.value
    .split(/[\s,]+/)
    .map((l) => l.trim())
    .filter((l) => l.startsWith('http'))
}

async function look() {
  const first = links()[0]
  if (!first) return
  items.value = []
  picked.value = {}
  looking.value = true
  try {
    preview.value = await probe(first)
  } catch (e) {
    preview.value = null
    toast.add({ title: 'Analyse impossible', description: String(e), color: 'error' })
  }
  looking.value = false
}

async function loadList() {
  const first = links()[0]
  if (!first) return
  listing.value = true
  try {
    const pl = await playlist(first)
    items.value = pl.entries
      .filter((e) => e.index !== null)
      .map((e) => ({
        index: e.index as number,
        title: e.title ?? `vidéo ${e.index}`,
        duration: e.duration,
        url: e.url ?? e.webpage_url ?? ''
      }))
    picked.value = Object.fromEntries(items.value.map((i) => [i.index, true]))
  } catch (e) {
    toast.add({ title: 'Playlist illisible', description: String(e), color: 'error' })
  }
  listing.value = false
}

async function search() {
  const text = query.value.trim()
  if (!text || !items.value.length) {
    hidden.value = []
    return
  }
  try {
    // `keep` contient des positions dans la liste envoyée, pas des numéros de vidéo.
    const keep = await filterPlaylist(text, items.value.map((i) => i.title))
    hidden.value = items.value.filter((_, pos) => !keep.includes(pos)).map((i) => i.index)
  } catch (e) {
    toast.add({ title: 'Recherche impossible', description: String(e), color: 'error' })
  }
}

/** Copie le chemin du fichier terminé (ou l'URL si le chemin manque). */
async function copyPath(job: Job) {
  try {
    await writeText(job.path || job.url)
    toast.add({ title: 'Copié', description: job.path || job.url, color: 'success' })
  } catch (e) {
    toast.add({ title: 'Copie impossible', description: String(e), color: 'error' })
  }
}

function pickAll(value: boolean) {
  // Ne coche que ce qui est visible : après une recherche, « Tout » = les résultats.
  picked.value = {
    ...picked.value,
    ...Object.fromEntries(visible.value.map((i) => [i.index, value]))
  }
}

// « 1-3,7 » : les plages consécutives sont compactées.
function selection(): string {
  const idx = items.value
    .filter((i) => picked.value[i.index])
    .map((i) => i.index)
    .sort((a, b) => a - b)
  const out: string[] = []
  for (let i = 0; i < idx.length; i++) {
    let j = i
    while (j + 1 < idx.length && idx[j + 1] === idx[j] + 1) j++
    out.push(j > i ? `${idx[i]}-${idx[j]}` : String(idx[i]))
    i = j
  }
  return out.join(',')
}

function add() {
  const list = links()
  if (!list.length) {
    toast.add({ title: 'Aucun lien valide', description: 'Colle au moins une URL commençant par http.', color: 'error' })
    return
  }
  busy.value = true
  const opts: Options = {
    quality: settings.quality,
    audio: mode.value === 'audio' ? settings.audioFormat : null,
    subs: settings.subs.trim() || null,
    lang: settings.lang.trim() || null,
    thumb: thumb.value,
    out_dir: settings.outDir || null,
    name: '%(title)s.%(ext)s',
    no_playlist: !allPlaylist.value,
    split_chapters: chapters.value && mode.value === 'video',
    embed_chapters: settings.embedChapters,
    sponsorblock: settings.sponsorblock === 'off' ? null : settings.sponsorblock,
    slow_mode: settings.slowMode,
    playlist_items: null,
    cookies: settings.cookies || null
  }
  const label =
    list.length === 1 && preview.value?.title ? preview.value.title : null

  // Une playlist sélectionnée devient un job par vidéo : progression, annulation et
  // reprise indépendantes, et la limite de simultanéité s'applique à chacune.
  const chosen = items.value.filter((i) => picked.value[i.index])
  const entries: { url: string; title: string; opts: Options }[] =
    chosen.length > 0
      ? chosen.map((i) => ({
          url: i.url,
          title: i.title,
          opts: { ...opts, no_playlist: true, playlist_items: null }
        }))
      : list.map((link) => ({
          url: link,
          title: label ?? link,
          opts: {
            ...opts,
            playlist_items: pickedCount.value > 0 && pickedCount.value < items.value.length ? selection() : null
          }
        }))

  for (const entry of entries.filter((e) => e.url.startsWith('http'))) {
    jobs.value.unshift({
      cid: `${Date.now()}-${Math.random().toString(16).slice(2)}`,
      id: '',
      url: entry.url,
      title: entry.title,
      opts: entry.opts,
      percent: 0,
      total: null,
      speed: null,
      eta: null,
      status: 'pending',
      path: null,
      message: '',
      attempts: 0,
      retryAt: null
    })
  }
  busy.value = false
  urls.value = ''
  preview.value = null
  items.value = []
  picked.value = {}
  pump()
}

function submitOnCtrlEnter(e: KeyboardEvent) {
  if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) add()
}
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-4 px-6 py-5">
    <UPageHeader
      title="Nouveaux téléchargements"
      :ui="{ root: 'py-0 border-0', title: 'text-xl font-semibold sm:text-xl!', description: 'text-sm' }"
    >
      <template #description>
        Une URL par ligne : vidéo, playlist ou liste de vidéos.
        <UKbd value="Ctrl" /> + <UKbd value="Entrée" /> lance tout.
      </template>
    </UPageHeader>

    <UCard :ui="{ body: 'p-4 sm:p-4' }">
      <div class="space-y-3">
        <UTextarea
          v-model="urls"
          :rows="3"
          placeholder="https://www.youtube.com/watch?v=…&#10;https://www.youtube.com/playlist?list=…"
          class="w-full"
          @focusout="look"
          @keydown="submitOnCtrlEnter"
        />

        <p v-if="looking" class="flex items-center gap-2 text-xs text-muted">
          <UIcon name="i-lucide-loader-circle" class="size-3 animate-spin" /> Analyse de l'URL…
        </p>

        <UCard v-if="preview" variant="subtle" :ui="{ body: 'p-3' }">
          <div class="flex items-center gap-3">
            <img v-if="preview.thumbnail" :src="preview.thumbnail" alt="" class="h-16 w-28 shrink-0 rounded object-cover" />
            <UUser
              class="min-w-0 flex-1"
              :name="preview.title ?? ''"
              :description="
                preview.duration ? `${preview.uploader ?? ''} · ${formatDuration(preview.duration)}` : (preview.uploader ?? '')
              "
              :ui="{ name: 'truncate', description: 'truncate' }"
            />
            <UBadge v-if="preview.is_playlist" size="sm" variant="subtle" color="info" class="shrink-0">playlist</UBadge>
          </div>
        </UCard>

        <div v-if="preview?.is_playlist" class="space-y-2">
          <div class="flex flex-wrap items-center gap-2">
            <UButton size="xs" variant="soft" icon="i-lucide-list-video" :loading="listing" @click="loadList">
              Choisir les vidéos
            </UButton>
            <template v-if="items.length">
              <UFieldGroup size="xs">
                <UButton variant="ghost" color="neutral" @click="pickAll(true)">Tout</UButton>
                <UButton variant="ghost" color="neutral" @click="pickAll(false)">Rien</UButton>
              </UFieldGroup>
              <span class="text-xs text-muted">
                {{
                  hidden.length
                    ? `${visiblePicked} / ${visible.length} affichées`
                    : `${pickedCount} / ${items.length} sélectionnées`
                }}
              </span>
            </template>
          </div>

          <UInput
            v-if="items.length"
            v-model="query"
            icon="i-lucide-search"
            size="sm"
            class="w-full"
            placeholder="Chercher par le sens du titre (ex. « les démos Blender »)"
            @keydown.enter="search"
            @keydown.esc="((query = ''), search())"
          >
            <template v-if="hidden.length" #trailing>
              <UButton
                color="neutral"
                variant="link"
                size="xs"
                icon="i-lucide-x"
                @click="((query = ''), search())"
              >
                {{ visible.length }} / {{ items.length }}
              </UButton>
            </template>
          </UInput>

          <UScrollArea v-if="items.length" class="max-h-56 rounded-lg border border-default">
            <div
              v-for="it in visible"
              :key="it.index"
              class="flex cursor-pointer items-center gap-3 border-b border-default px-3 py-2 text-sm last:border-b-0 hover:bg-elevated/40"
              @click="picked[it.index] = !picked[it.index]"
            >
              <UCheckbox :model-value="picked[it.index]" class="pointer-events-none" />
              <span class="w-6 shrink-0 text-xs tabular-nums text-muted">{{ it.index }}</span>
              <span class="min-w-0 flex-1 truncate">{{ it.title }}</span>
              <span class="shrink-0 text-xs text-muted">{{ it.duration ? formatDuration(it.duration) : '' }}</span>
            </div>
          </UScrollArea>
        </div>

        <div class="grid grid-cols-2 gap-4">
          <UFormField label="Type">
            <USelect
              v-model="mode"
              :items="[{ label: 'Vidéo', value: 'video' }, { label: 'Audio seul', value: 'audio' }]"
              class="w-full"
            />
          </UFormField>
          <UFormField v-if="mode === 'video'" label="Qualité">
            <USelect v-model="quality" :items="qualities" class="w-full" />
          </UFormField>
          <UFormField v-else label="Format audio">
            <USelect v-model="audioFormat" :items="audioFormats" class="w-full" />
          </UFormField>
        </div>

        <div class="flex flex-wrap items-end gap-x-6 gap-y-3">
          <USwitch v-model="thumb" label="Miniature" class="pb-2" />
          <USwitch v-if="!items.length" v-model="allPlaylist" label="Toute la playlist" class="pb-2" />
          <USwitch
            v-if="mode === 'video'"
            v-model="chapters"
            label="Découper par chapitres"
            class="pb-2"
          />
          <UFormField label="Sous-titres" help="vide = aucun">
            <UInput v-model="subs" size="sm" placeholder="fr, en" class="w-40" />
          </UFormField>
        </div>

        <div class="flex justify-end">
          <UButton icon="i-lucide-download" :loading="busy" @click="add">Télécharger</UButton>
        </div>
      </div>
    </UCard>

    <UEmpty
      v-if="!jobs.length"
      variant="naked"
      size="sm"
      title="Aucun téléchargement en cours"
      description="Colle une URL ci-dessus, puis lance le téléchargement."
      :ui="{ root: 'p-4', header: 'gap-1' }"
    />

    <section v-if="jobs.length" class="space-y-2">
      <div class="flex items-center gap-2">
        <USeparator :label="pending ? `File d'attente — ${running} en cours, ${pending} en attente` : `File d'attente — ${running} en cours`" class="flex-1" />
        <UButton v-if="finished" size="xs" variant="ghost" color="neutral" icon="i-lucide-trash-2" @click="clearFinished">
          Nettoyer
        </UButton>
      </div>

      <UCard v-for="job in jobs" :key="job.cid" :ui="{ body: 'p-3 sm:p-4' }">
        <div class="space-y-2">
          <div class="flex items-center gap-2">
            <UIcon
              :name="
                job.status === 'done'
                  ? 'i-lucide-check-circle-2'
                  : job.status === 'error'
                    ? 'i-lucide-circle-alert'
                    : job.status === 'cancelled'
                      ? 'i-lucide-ban'
                      : job.status === 'pending'
                        ? 'i-lucide-clock'
                        : 'i-lucide-loader-circle'
              "
              :class="[
                'size-4 shrink-0',
                job.status === 'done'
                  ? 'text-success'
                  : job.status === 'error'
                    ? 'text-error'
                    : job.status === 'cancelled' || job.status === 'pending'
                      ? 'text-muted'
                      : 'animate-spin text-primary'
              ]"
            />
            <p class="min-w-0 flex-1 truncate text-sm">{{ job.title }}</p>
            <span v-if="job.status === 'running' || job.status === 'done'" class="text-xs tabular-nums text-muted">
              {{ job.percent.toFixed(0) }} %
            </span>
            <UTooltip v-if="job.status === 'running'" text="Annuler">
              <UButton icon="i-lucide-x" size="xs" color="neutral" variant="ghost" @click="stop(job.cid)" />
            </UTooltip>
            <UTooltip v-if="job.status === 'pending'" text="Retirer de la file">
              <UButton icon="i-lucide-x" size="xs" color="neutral" variant="ghost" @click="stop(job.cid)" />
            </UTooltip>
            <UTooltip v-if="job.status === 'error'" text="Réessayer">
              <UButton icon="i-lucide-rotate-ccw" size="xs" color="neutral" variant="ghost" @click="retry(job.cid)" />
            </UTooltip>
            <UTooltip v-if="job.status === 'done'" text="Copier le chemin">
              <UButton icon="i-lucide-copy" size="xs" color="neutral" variant="ghost" @click="copyPath(job)" />
            </UTooltip>
            <UTooltip v-if="job.status === 'done'" text="Ouvrir le dossier">
              <UButton
                icon="i-lucide-folder-open"
                size="xs"
                color="neutral"
                variant="ghost"
                @click="reveal(job.path ?? settings.outDir)"
              />
            </UTooltip>
          </div>

          <UProgress
            v-if="job.status !== 'pending'"
            :model-value="job.percent"
            size="sm"
            :color="job.status === 'error' ? 'error' : job.status === 'done' ? 'success' : job.status === 'cancelled' ? 'neutral' : 'primary'"
          />

          <p v-if="job.status === 'pending'" class="text-xs text-muted">
            {{ pendingLabel(job) }}
          </p>
          <p v-else-if="job.status === 'running'" class="text-xs text-muted">
            {{ [job.total, job.speed, job.eta && `reste ${job.eta}`].filter(Boolean).join(' · ') || 'démarrage…' }}
          </p>
          <p v-else-if="job.status === 'error'" class="text-xs text-error">{{ job.message }}</p>
          <p v-else-if="job.status === 'cancelled'" class="text-xs text-muted">{{ job.message }}</p>
          <p v-else class="truncate text-xs text-muted">{{ job.path }}</p>
        </div>
      </UCard>
    </section>
  </div>
</template>
