import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'

const origin = 'https://shuakami.github.io/gagadown/'
const repo = 'https://github.com/shuakami/gagadown'
const languages = [
  {
    lang: 'zh-CN', locale: 'zh_CN', path: '',
    title: 'GaGaDown 下载 — 适用于 Windows 和 Linux 的开源下载器',
    intro: '是一款轻量、美观的开源桌面下载器，支持 Windows 和 Linux。多连接动态分段、多线路竞速，网络中断后也能断点续传。装上扩展，一键接管 Chrome 和 Edge 下载。',
    alt: 'GaGaDown 下载列表、传输速度与任务详情',
    action: '下载 GaGaDown', extensions: 'Chrome 扩展', switch: 'English',
  },
  {
    lang: 'en', locale: 'en_US', path: 'en/',
    title: 'GaGaDown — Open-source download manager for Windows and Linux',
    intro: 'is a lightweight, open-source download manager for Windows and Linux. It splits files across connections, races routes and resumes interrupted transfers. Start downloads right from Chrome or Edge.',
    alt: 'GaGaDown download queue, transfer speeds and task details',
    action: 'Download GaGaDown', extensions: 'Chrome extension', switch: '中文',
  },
]

export function render(template, english, dev = false) {
  const [page, other] = english ? [languages[1], languages[0]] : languages
  const url = origin + page.path
  const description = 'GaGaDown ' + page.intro
  const preview = origin + 'social-preview.png'
  const data = {
    '@context': 'https://schema.org', '@type': 'SoftwareApplication',
    name: 'GaGaDown', url, description, inLanguage: page.lang,
    applicationCategory: 'UtilitiesApplication', operatingSystem: ['Windows', 'Linux'],
    downloadUrl: repo + '/releases/latest', screenshot: preview, sameAs: repo,
    license: 'https://www.gnu.org/licenses/gpl-3.0.html',
    offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
  }
  const head = `
    <title>${page.title}</title>
    <meta name="description" content="${description}">
    <link rel="canonical" href="${url}">
    <link rel="alternate" hreflang="zh-CN" href="${origin}">
    <link rel="alternate" hreflang="en" href="${origin}en/">
    <link rel="alternate" hreflang="x-default" href="${origin}">
    <meta property="og:type" content="website">
    <meta property="og:site_name" content="GaGaDown">
    <meta property="og:locale" content="${page.locale}">
    <meta property="og:locale:alternate" content="${other.locale}">
    <meta property="og:url" content="${url}">
    <meta property="og:title" content="${page.title}">
    <meta property="og:description" content="${description}">
    <meta property="og:image" content="${preview}">
    <meta property="og:image:width" content="1280">
    <meta property="og:image:height" content="640">
    <meta property="og:image:alt" content="${page.alt}">
    <meta name="twitter:card" content="summary_large_image">
    <meta name="twitter:title" content="${page.title}">
    <meta name="twitter:description" content="${description}">
    <meta name="twitter:image" content="${preview}">
    <meta name="twitter:image:alt" content="${page.alt}">
    <script type="application/ld+json">${JSON.stringify(data)}</script>`
  const vars = {
    lang: page.lang, head, intro: page.intro, switch: page.switch, alternate: other.lang,
    languageUrl: (dev ? '/' : new URL(origin).pathname) + other.path,
    action: page.action, extensions: page.extensions,
  }
  return template.replace(/\{\{(\w+)\}\}/g, (_, k) => vars[k])
}

export function publishHtml() {
  const template = readFileSync('dist/index.html', 'utf8')
  mkdirSync('dist/en', { recursive: true })
  for (const lang of languages) {
    writeFileSync('dist/' + lang.path + 'index.html', render(template, lang.lang === 'en'))
  }
  const entries = languages.map(({ path }) => '<url><loc>' + origin + path + '</loc></url>')
  writeFileSync('dist/sitemap.xml', '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' + entries.join('\n') + '\n</urlset>\n')
  for (const font of ['inter', 'newsreader', 'geist-mono']) {
    writeFileSync('dist/' + font + '-LICENSE.txt', readFileSync('node_modules/@fontsource-variable/' + font + '/LICENSE'))
  }
}
