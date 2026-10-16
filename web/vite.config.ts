import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

// Mirrors nginx.conf: notification routes go to the notifications service, the rest
// of /api to core-api. Start the backend with `docker compose up -d` first.
const core = process.env.CORE_URL ?? 'http://127.0.0.1:8080'
const notifications = process.env.NOTIFICATIONS_URL ?? 'http://127.0.0.1:8081'

export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      '/api/v1/notifications': notifications,
      '/api/v1/subscriptions': notifications,
      '/api': core,
    },
  },
})
