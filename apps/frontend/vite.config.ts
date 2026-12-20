import { defineConfig } from 'vitest/config'
import react from '@vitejs/plugin-react'

export default defineConfig({
  plugins: [react()],
  server: { port: 5173, strictPort: true, watch: { usePolling: true, interval: 400 } },
  build: { target: 'es2020' },
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.{ts,tsx}'],
    globals: false,
    server: {
      deps: {
        inline: ['@material/material-color-utilities'],
      },
    },
  },
})
