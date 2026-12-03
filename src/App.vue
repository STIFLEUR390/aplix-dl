<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import type { NavigationMenuItem } from '@nuxt/ui'
import { diagnose, type Diagnostic } from './lib/api'
import QueueView from './views/QueueView.vue'
import SettingsView from './views/SettingsView.vue'

const tab = ref<'queue' | 'settings'>('queue')
const diag = ref<Diagnostic | null>(null)

const open = ref(localStorage.getItem('aplix-dl.sidebar') !== 'false')
watch(open, (v) => localStorage.setItem('aplix-dl.sidebar', String(v)))

const items = computed<NavigationMenuItem[]>(() => [
  {
    label: "File d'attente",
    icon: 'i-lucide-list-video',
    active: tab.value === 'queue',
    onSelect: () => (tab.value = 'queue'),
  },
  {
    label: 'Réglages',
    icon: 'i-lucide-settings',
    active: tab.value === 'settings',
    onSelect: () => (tab.value = 'settings'),
  },
])

async function refresh() {
  diag.value = await diagnose()
}

onMounted(refresh)
</script>

<template>
  <UApp>
    <div class="flex h-screen bg-default text-default">
      <USidebar
        v-model:open="open"
        collapsible="icon"
        rail
        breakpoint="md"
        :ui="{ container: 'h-full' }"
      >
        <template #header>
          <img src="/logo.png" alt="" class="size-6 shrink-0" />
          <span v-if="open" class="truncate text-sm font-semibold tracking-tight">Aplix Downloader</span>
        </template>

        <UNavigationMenu
          :items="items"
          orientation="vertical"
          :ui="{ link: 'p-1.5 overflow-hidden' }"
        />

        <template #footer>
          <div class="flex items-center gap-2 overflow-hidden">
            <span
              class="size-2 shrink-0 rounded-full"
              :class="diag?.ok ? 'bg-success' : 'bg-error'"
            />
            <span v-if="open" class="truncate text-xs text-muted">
              {{ diag?.ok ? 'prêt' : 'dépendances incomplètes' }}
            </span>
          </div>
        </template>
      </USidebar>

      <div class="flex min-w-0 flex-1 flex-col">
        <div class="flex h-(--ui-header-height) shrink-0 items-center gap-2 border-b border-default px-4">
          <UButton
            icon="i-lucide-panel-left"
            color="neutral"
            variant="ghost"
            aria-label="Afficher ou masquer le menu"
            @click="open = !open"
          />
          <span class="text-sm font-medium">
            {{ tab === 'queue' ? "File d'attente" : 'Réglages' }}
          </span>
        </div>

        <main class="min-h-0 flex-1 overflow-y-auto">
          <UAlert
            v-if="diag?.hint"
            class="mx-4 mt-4"
            color="warning"
            variant="subtle"
            icon="i-lucide-triangle-alert"
            :description="diag.hint"
          />
          <!-- v-show : la file d'attente garde son état et ses écouteurs quand on change d'onglet. -->
          <QueueView v-show="tab === 'queue'" />
          <SettingsView v-show="tab !== 'queue'" :diag="diag" @refresh="refresh" />
        </main>
      </div>
    </div>
  </UApp>
</template>
