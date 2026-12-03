<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { cancel, download, formatDuration, onJob, probe, reveal, type JobEvent, type Options, type Probe } from '../lib/api'
import { settings } from '../lib/settings'

interface Job {
  id: string
  url: string
  title: string
  percent: number
  total: string | null
  speed: string | null
  eta: string | null
  status: 'running' | 'done' | 'error' | 'cancelled'
  path: string | null
  message: string
}

const urls = ref('')
const mode = ref<'video' | 'audio'>('video')
const thumb = ref(settings.thumb)
const allPlaylist = ref(true)
const preview = ref<Probe | null>(null)
const jobs = ref<Job[]>([])
const busy = ref(false)
const toast = useToast()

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

let unlisten: (() => void) | undefined
onMounted(async () => {
  unlisten = await onJob(apply)
})
onUnmounted(() => unlisten?.())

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
  } else {
    if (job.status === 'cancelled') return // le SIGTERM de l'annulation n'est pas une erreur
    job.status = 'error'
    job.message = event.message
  }
}

async function stop(id: string) {
  const job = jobs.value.find((j) => j.id === id)
  if (job) {
    job.status = 'cancelled'
    job.message = 'annulé'
  }
  await cancel(id)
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
  try {
    preview.value = await probe(first)
  } catch {
    preview.value = null
  }
}

async function add() {
  const list = links()
  if (!list.length) {
    toast.add({ title: 'Aucun lien valide', description: 'Colle au moins une URL commençant par http.', color: 'error' })
    return
  }
  busy.value = true
  for (const link of list) {
    const opts: Options = {
      quality: settings.quality,
      audio: mode.value === 'audio' ? settings.audioFormat : null,
      subs: settings.subs.trim() || null,
      lang: settings.lang.trim() || null,
      thumb: thumb.value,
      out_dir: settings.outDir || null,
      name: '%(title)s.%(ext)s',
      no_playlist: !allPlaylist.value,
      cookies: settings.cookies || null
    }
    try {
      const id = await download(link, opts)
      jobs.value.unshift({
        id,
        url: link,
        title: list.length === 1 && preview.value?.title ? preview.value.title : link,
        percent: 0,
        total: null,
        speed: null,
        eta: null,
        status: 'running',
        path: null,
        message: ''
      })
    } catch (e) {
      toast.add({ title: 'Lancement impossible', description: String(e), color: 'error' })
    }
  }
  busy.value = false
  urls.value = ''
  preview.value = null
}

function submitOnCtrlEnter(e: KeyboardEvent) {
  if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) add()
}
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-6 px-6 py-6">
    <header class="space-y-1">
      <h1 class="text-xl font-semibold">Nouveaux téléchargements</h1>
      <p class="text-sm text-muted">Une URL par ligne : vidéo, playlist ou liste de vidéos. Ctrl+Entrée lance tout.</p>
    </header>

    <UCard>
      <div class="space-y-4">
        <UTextarea
          v-model="urls"
          :rows="3"
          placeholder="https://www.youtube.com/watch?v=…&#10;https://www.youtube.com/playlist?list=…"
          class="w-full"
          @blur="look"
          @keydown="submitOnCtrlEnter"
        />

        <div v-if="preview" class="flex gap-3 rounded-lg border border-default p-3">
          <img v-if="preview.thumbnail" :src="preview.thumbnail" alt="" class="h-16 w-28 shrink-0 rounded object-cover" />
          <div class="min-w-0 space-y-0.5 text-sm">
            <p class="truncate font-medium">{{ preview.title }}</p>
            <p class="truncate text-muted">
              {{ preview.uploader }}<span v-if="preview.duration"> · {{ formatDuration(preview.duration) }}</span>
            </p>
            <UBadge v-if="preview.is_playlist" size="sm" variant="subtle" color="info">playlist</UBadge>
          </div>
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
          <USwitch v-model="allPlaylist" label="Toute la playlist" class="pb-2" />
          <UFormField label="Sous-titres" help="vide = aucun">
            <UInput v-model="subs" size="sm" placeholder="fr, en" class="w-40" />
          </UFormField>
        </div>

        <div class="flex justify-end">
          <UButton icon="i-lucide-download" :loading="busy" @click="add">Télécharger</UButton>
        </div>
      </div>
    </UCard>

    <section v-if="!jobs.length" class="px-1 text-sm text-muted">Aucun téléchargement en cours.</section>

    <section v-if="jobs.length" class="space-y-2">
      <h2 class="px-1 text-sm font-medium text-muted">File d'attente</h2>

      <UCard v-for="job in jobs" :key="job.id" :ui="{ body: 'p-3 sm:p-4' }">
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
                      : 'i-lucide-loader-circle'
              "
              :class="[
                'size-4 shrink-0',
                job.status === 'done'
                  ? 'text-success'
                  : job.status === 'error'
                    ? 'text-error'
                    : job.status === 'cancelled'
                      ? 'text-muted'
                      : 'animate-spin text-primary'
              ]"
            />
            <p class="min-w-0 flex-1 truncate text-sm">{{ job.title }}</p>
            <span class="text-xs tabular-nums text-muted">{{ job.percent.toFixed(0) }} %</span>
            <UButton
              v-if="job.status === 'running'"
              icon="i-lucide-x"
              size="xs"
              color="neutral"
              variant="ghost"
              @click="stop(job.id)"
            />
            <UButton
              v-if="job.status === 'done'"
              icon="i-lucide-folder-open"
              size="xs"
              color="neutral"
              variant="ghost"
              @click="reveal(job.path ?? settings.outDir)"
            />
          </div>

          <UProgress
            :model-value="job.percent"
            size="sm"
            :color="job.status === 'error' ? 'error' : job.status === 'done' ? 'success' : job.status === 'cancelled' ? 'neutral' : 'primary'"
          />

          <p v-if="job.status === 'running'" class="text-xs text-muted">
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
