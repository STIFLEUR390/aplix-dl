import * as Sentry from '@sentry/vue'
import { defaultOptions } from 'tauri-plugin-sentry-api'
import type { Integration } from '@sentry/core'
import type { App } from 'vue'

/** Même DSN que le backend Rust ; surchargeable au build par `VITE_SENTRY_DSN`. */
const DSN =
  import.meta.env.VITE_SENTRY_DSN ??
  'https://4ec2f60eab9a460c877941231e6cd30b@rustrak-api.applix.fr/11'

/**
 * Initialise le SDK navigateur de Sentry pour Vue.
 *
 * L'injection automatique du plugin Tauri est désactivée côté Rust
 * (`JavaScriptOptions::no_injection`) : ce fichier est la seule init, mais elle
 * réutilise le `transport` et le `beforeBreadcrumb` du plugin, donc les
 * événements partent toujours par le backend Rust. Le client `@sentry/vue`
 * ajoute la capture des erreurs de rendu Vue et de son router.
 */
export function initSentry(app: App) {
  const baseIntegrations = defaultOptions.integrations as (
    defaults: Integration[]
  ) => Integration[]

  Sentry.init({
    ...defaultOptions,
    app,
    dsn: DSN,
    environment: import.meta.env.PROD ? 'production' : 'development',
    integrations: (defaults) => [...baseIntegrations(defaults), Sentry.browserTracingIntegration()],
    // Pas de Session Replay ni de widget de retour : l'app enregistre des URLs
    // et des chemins locaux, on ne veut pas de capture DOM.
    tracesSampleRate: import.meta.env.PROD ? 0.1 : 1.0
  })

  return Sentry
}

export { Sentry }
