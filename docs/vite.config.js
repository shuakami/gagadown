import { defineConfig } from 'vite'
import { publishHtml, render } from './site.mjs'

export default defineConfig(({ command }) => ({
  base: command === 'build' ? '/gagadown/' : '/',
  plugins: [{
    name: 'gagadown-pages',
    transformIndexHtml(html, ctx) {
      if (ctx.server) return render(html, ctx.originalUrl?.split('?')[0] === '/en/', true)
    },
    writeBundle() { publishHtml() },
  }],
  build: {
    rolldownOptions: {
      onwarn(warning, warn) {
        // Base UI and Lucide client-component markers need no server boundary in this static site.
        if (warning.code === 'MODULE_LEVEL_DIRECTIVE' && warning.message.includes('use client')) return
        warn(warning)
      },
    },
  },
}))
