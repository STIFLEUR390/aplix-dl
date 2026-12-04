import './assets/main.css'

import { createApp } from 'vue'
import ui from '@nuxt/ui/vue-plugin'
import App from './App.vue'
import { initSentry } from './lib/sentry'

const app = createApp(App)
initSentry(app)
app.use(ui).mount('#app')
