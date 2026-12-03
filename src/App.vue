<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { diagnose, type Diagnostic } from './lib/api'
import QueueView from './views/QueueView.vue'
import SettingsView from './views/SettingsView.vue'

const tab = ref<'queue' | 'settings'>('queue')
const diag = ref<Diagnostic | null>(null)

async function refresh() {
  diag.value = await diagnose()
}

onMounted(refresh)
</script>

<template>
  <UApp>
    <div class="flex h-screen bg-default text-default">
      <aside class="flex w-56 shrink-0 flex-col border-r border-default bg-elevated/30">
        <div class="flex items-center gap-2 px-4 py-5">
          <UIcon name="i-lucide-download" class="size-5 text-primary" />
          <span class="text-sm font-semibold tracking-tight">Aplix Downloader</span>
        </div>

        <nav class="flex flex-col gap-1 px-2">
          <UButton
            icon="i-lucide-list-video"
            :variant="tab === 'queue' ? 'soft' : 'ghost'"
            :color="tab === 'queue' ? 'primary' : 'neutral'"
            block
            justify="start"
            @click="tab = 'queue'"
          >
            File d'attente
          </UButton>
          <UButton
            icon="i-lucide-settings"
            :variant="tab === 'settings' ? 'soft' : 'ghost'"
            :color="tab === 'settings' ? 'primary' : 'neutral'"
            block
            justify="start"
            @click="tab = 'settings'"
          >
            Réglages
          </UButton>
        </nav>

        <div class="mt-auto space-y-2 p-3">
          <UBadge v-if="diag" :color="diag.ok ? 'success' : 'error'" variant="subtle" size="sm">
            {{ diag.ok ? 'prêt' : 'dépendances incomplètes' }}
          </UBadge>
          <UAlert v-if="diag?.hint" color="warning" variant="subtle" icon="i-lucide-triangle-alert" :description="diag.hint" />
        </div>
      </aside>

      <main class="min-w-0 flex-1 overflow-y-auto">
        <QueueView v-if="tab === 'queue'" />
        <SettingsView v-else :diag="diag" @refresh="refresh" />
      </main>
    </div>
  </UApp>
</template>
