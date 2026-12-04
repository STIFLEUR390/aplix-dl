<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { getVersion } from '@tauri-apps/api/app'
import { check } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'
import { useToast } from '@nuxt/ui/composables'
import { reveal, type Diagnostic } from '../lib/api'
import { settings } from '../lib/settings'

const props = defineProps<{ diag: Diagnostic | null }>()
const emit = defineEmits<{ refresh: [] }>()

const checking = ref(false)
const toast = useToast()

const version = ref('')
const update = ref<{ version: string; body: string | null } | null>(null)
const lookingForUpdate = ref(false)
const installing = ref(false)
const progress = ref(0)

onMounted(async () => {
  version.value = await getVersion()
})

async function checkUpdate() {
  lookingForUpdate.value = true
  try {
    const found = await check()
    update.value = found ? { version: found.version, body: found.body ?? null } : null
    if (!found) toast.add({ title: 'À jour', description: `Version ${version.value}`, color: 'success' })
  } catch (e) {
    toast.add({ title: 'Vérification impossible', description: String(e), color: 'error' })
  }
  lookingForUpdate.value = false
}

async function installUpdate() {
  installing.value = true
  progress.value = 0
  try {
    const found = await check()
    if (!found) return
    let total = 0
    let done = 0
    await found.downloadAndInstall((event) => {
      if (event.event === 'Started') total = event.data.contentLength ?? 0
      if (event.event === 'Progress') done += event.data.chunkLength
      if (total) progress.value = Math.round((done / total) * 100)
    })
    await relaunch()
  } catch (e) {
    toast.add({ title: 'Installation impossible', description: String(e), color: 'error' })
  }
  installing.value = false
}

const outDir = computed({ get: () => settings.outDir, set: (v) => (settings.outDir = String(v)) })
const cookies = computed({ get: () => settings.cookies, set: (v) => (settings.cookies = String(v)) })
const subs = computed({ get: () => settings.subs, set: (v) => (settings.subs = String(v)) })
const lang = computed({ get: () => settings.lang, set: (v) => (settings.lang = String(v)) })
const thumb = computed({ get: () => settings.thumb, set: (v) => (settings.thumb = Boolean(v)) })
const embedChapters = computed({ get: () => settings.embedChapters, set: (v) => (settings.embedChapters = Boolean(v)) })
const slowMode = computed({ get: () => settings.slowMode, set: (v) => (settings.slowMode = Boolean(v)) })
const maxParallel = computed({
  get: () => settings.maxParallel,
  set: (v) => (settings.maxParallel = Math.min(6, Math.max(1, Number(v) || 1)))
})
const retryDelay = computed({
  get: () => settings.retryDelay,
  set: (v) => (settings.retryDelay = Math.min(120, Math.max(1, Number(v) || 5)))
})
const maxRetries = computed({
  get: () => settings.maxRetries,
  set: (v) => (settings.maxRetries = Math.min(5, Math.max(0, Number(v) || 0)))
})

const sponsorOptions = [
  { label: 'Désactivé', value: 'off' },
  { label: 'Marquer les segments', value: 'mark' },
  { label: 'Supprimer les segments', value: 'remove' }
]

async function pickDir() {
  const dir = await open({ directory: true, multiple: false, defaultPath: settings.outDir || undefined })
  if (typeof dir === 'string') settings.outDir = dir
}

async function pickCookies() {
  const file = await open({ multiple: false, filters: [{ name: 'cookies.txt', extensions: ['txt'] }] })
  if (typeof file === 'string') settings.cookies = file
}

function recheck() {
  checking.value = true
  emit('refresh')
  setTimeout(() => (checking.value = false), 600)
}
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-4 px-6 py-5">
    <UPageHeader
      title="Réglages"
      description="Valeurs par défaut des prochains téléchargements. Le français est la langue de référence."
      :ui="{ root: 'py-0 border-0', title: 'text-xl font-semibold sm:text-xl!', description: 'text-sm' }"
    />

    <UCard>
      <div class="space-y-5">
        <UFormField label="Dossier de sortie" help="Vide = dossier Téléchargements du système.">
          <UFieldGroup class="w-full">
            <UInput v-model="outDir" readonly placeholder="/home/…/Téléchargements" class="flex-1" />
            <UTooltip text="Choisir un dossier">
              <UButton icon="i-lucide-folder-open" color="neutral" variant="outline" @click="pickDir" />
            </UTooltip>
            <UTooltip v-if="outDir" text="Vider">
              <UButton icon="i-lucide-x" color="neutral" variant="outline" @click="outDir = ''" />
            </UTooltip>
          </UFieldGroup>
        </UFormField>

        <UFormField label="Langue" help="Langue des métadonnées et piste audio préférée.">
          <UInput v-model="lang" placeholder="fr" class="w-24" />
        </UFormField>

        <UFormField label="Sous-titres par défaut" help="Langues séparées par une virgule, ex. fr ou fr,en. Vide = aucun.">
          <UInput v-model="subs" placeholder="fr" class="w-40" />
        </UFormField>

        <USwitch v-model="thumb" label="Enregistrer la miniature" />
        <USwitch v-model="embedChapters" label="Incruster les chapitres dans le fichier" />

        <UFormField label="Cookies (export navigateur, cookies.txt)" help="Pour les vidéos privées ou réservées aux membres.">
          <UFieldGroup class="w-full">
            <UInput v-model="cookies" readonly placeholder="aucun" class="flex-1" />
            <UTooltip text="Choisir un cookies.txt">
              <UButton icon="i-lucide-file-key" color="neutral" variant="outline" @click="pickCookies" />
            </UTooltip>
            <UTooltip v-if="cookies" text="Vider">
              <UButton icon="i-lucide-x" color="neutral" variant="outline" @click="cookies = ''" />
            </UTooltip>
          </UFieldGroup>
        </UFormField>
      </div>
    </UCard>

    <UCard>
      <template #header>
        <h2 class="text-sm font-medium">Téléchargements</h2>
      </template>

      <div class="space-y-5">
        <UFormField label="Téléchargements simultanés" help="1 à 6. Au-delà, YouTube limite les requêtes.">
          <UInput v-model="maxParallel" type="number" min="1" max="6" class="w-24" />
        </UFormField>

        <UFormField
          label="Reprise après erreur de quota"
          help="Délai avant de relancer un téléchargement refusé (HTTP 429, 5xx, réseau)."
        >
          <UFieldGroup>
            <UInput v-model="retryDelay" type="number" min="1" max="120" class="w-24" />
            <UButton color="neutral" variant="outline" tabindex="-1" class="pointer-events-none">minutes</UButton>
          </UFieldGroup>
        </UFormField>

        <UFormField label="Reprises automatiques" help="0 = jamais relancer sans action.">
          <UInput v-model="maxRetries" type="number" min="0" max="5" class="w-24" />
        </UFormField>

        <UFormField label="SponsorBlock" help="Coupe ou marque les segments sponsorisés, intro, outro, auto-promo.">
          <USelect v-model="settings.sponsorblock" :items="sponsorOptions" class="w-56" />
        </UFormField>

        <USwitch v-model="slowMode" label="Mode prudent (espace les requêtes)" />
      </div>
    </UCard>

    <UCard>
      <template #header>
        <div class="flex items-center justify-between">
          <h2 class="text-sm font-medium">Dépendances</h2>
          <UTooltip text="Relancer le diagnostic">
            <UButton size="xs" variant="ghost" icon="i-lucide-refresh-cw" :loading="checking" @click="recheck" />
          </UTooltip>
        </div>
      </template>

      <dl v-if="props.diag" class="space-y-2 text-sm">
        <div class="flex items-center gap-2">
          <UIcon :name="props.diag.yt_dlp ? 'i-lucide-check' : 'i-lucide-x'" :class="props.diag.yt_dlp ? 'text-success' : 'text-error'" />
          <dt class="w-24 text-muted">yt-dlp</dt>
          <dd class="min-w-0 flex-1 truncate">{{ props.diag.yt_dlp_version ?? 'introuvable' }}</dd>
        </div>
        <div class="flex items-center gap-2">
          <UIcon :name="props.diag.ffmpeg ? 'i-lucide-check' : 'i-lucide-x'" :class="props.diag.ffmpeg ? 'text-success' : 'text-error'" />
          <dt class="w-24 text-muted">ffmpeg</dt>
          <dd class="min-w-0 flex-1 truncate">{{ props.diag.ffmpeg_version ?? 'introuvable' }}</dd>
        </div>
        <div class="flex items-center gap-2">
          <UIcon :name="props.diag.js_runtime ? 'i-lucide-check' : 'i-lucide-minus'" :class="props.diag.js_runtime ? 'text-success' : 'text-muted'" />
          <dt class="w-24 text-muted">runtime JS</dt>
          <dd class="min-w-0 flex-1 truncate">{{ props.diag.js_runtime ?? 'aucun (certaines vidéos échoueront)' }}</dd>
        </div>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-folder" class="text-muted" />
          <dt class="w-24 text-muted">sortie</dt>
          <dd class="min-w-0 flex-1 truncate">{{ outDir || props.diag.out_dir }}</dd>
          <UTooltip text="Ouvrir le dossier">
            <UButton size="xs" variant="ghost" icon="i-lucide-folder-open" @click="reveal(outDir)" />
          </UTooltip>
        </div>
      </dl>

      <UAlert
        v-if="props.diag?.hint"
        class="mt-4"
        color="warning"
        variant="subtle"
        icon="i-lucide-triangle-alert"
        :description="props.diag.hint"
      />
    </UCard>

    <UCard>
      <template #header>
        <div class="flex items-center justify-between">
          <h2 class="text-sm font-medium">Application</h2>
          <UButton
            size="xs"
            variant="soft"
            icon="i-lucide-cloud-download"
            :loading="lookingForUpdate"
            @click="checkUpdate"
          >
            Vérifier les mises à jour
          </UButton>
        </div>
      </template>

      <div class="space-y-3 text-sm">
        <div class="flex items-center gap-2">
          <dt class="w-24 text-muted">version</dt>
          <dd class="min-w-0 flex-1 truncate">{{ version || '…' }}</dd>
        </div>

        <UAlert
          v-if="update"
          color="info"
          variant="subtle"
          icon="i-lucide-arrow-down-circle"
          :title="`Version ${update.version} disponible`"
          :description="update.body ?? undefined"
        />

        <div v-if="update" class="flex items-center gap-2">
          <UButton size="sm" :loading="installing" icon="i-lucide-download" @click="installUpdate">
            Installer et redémarrer
          </UButton>
          <UProgress v-if="installing" v-model="progress" size="sm" class="flex-1" />
        </div>
      </div>
    </UCard>
  </div>
</template>
