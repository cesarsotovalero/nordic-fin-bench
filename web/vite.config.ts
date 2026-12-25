import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  // Relative addresses, so that the exported site works in any folder, such as on GitHub Pages.
  base: './',
  plugins: [react()],
  server: { proxy: { '/api': 'http://127.0.0.1:8080' } },
})
