import { useEffect, useState } from 'react'

export const repo = 'https://github.com/shuakami/gagadown'
export const store = 'https://chromewebstore.google.com/detail/dchaceihdgmmblaalchfafmnalhjpiip'

const artifacts = {
  windows: /^GagaDown-Setup-[\d.]+\.exe$/i,
  portable: /^GagaDown-[\d.]+-portable\.exe$/i,
  linux: /^GagaDown-[\d.]+-linux-x86_64\.tar\.gz$/i,
  flatpak: /^GagaDown-[\d.]+-linux-x86_64\.flatpak$/i,
}

function parseRelease({ tag_name, assets }) {
  if (!/^v[\d.]+$/.test(tag_name)) throw Error('Unknown release')
  const root = repo + '/releases/download/' + tag_name + '/'
  const downloads = {}
  for (const [key, format] of Object.entries(artifacts)) {
    const asset = assets.find(a => format.test(a.name) && a.browser_download_url === root + a.name)
    if (asset) downloads[key] = asset.browser_download_url
  }
  if (!downloads.windows || !downloads.linux) throw Error('Missing desktop packages')
  return { tag: tag_name, downloads, url: repo + '/releases/tag/' + tag_name }
}

// A working, versioned release keeps the buttons usable if GitHub rate limits the API.
const version = '0.1.36'
const fallbackUrl = repo + '/releases/download/v' + version + '/GagaDown-'
const fallback = {
  tag: 'v' + version,
  url: repo + '/releases/tag/v' + version,
  downloads: {
    windows: fallbackUrl + 'Setup-' + version + '.exe',
    portable: fallbackUrl + version + '-portable.exe',
    linux: fallbackUrl + version + '-linux-x86_64.tar.gz',
    flatpak: fallbackUrl + version + '-linux-x86_64.flatpak',
  },
}

export function useRelease() {
  const [release, setRelease] = useState(fallback)
  useEffect(() => {
    const controller = new AbortController()
    const timer = setTimeout(() => controller.abort(), 5000)
    fetch('https://api.github.com/repos/shuakami/gagadown/releases/latest', {
      signal: controller.signal, referrerPolicy: 'no-referrer',
    }).then(response => {
      if (!response.ok) throw Error(response.status)
      return response.json()
    }).then(parseRelease).then(setRelease).catch(() => {
      // Keep the bundled version and its matching release notes.
    }).finally(() => clearTimeout(timer))
    return () => { clearTimeout(timer); controller.abort() }
  }, [])
  return release
}

export function desktopPlatform() {
  const { userAgent, platform, userAgentData } = navigator
  if (userAgentData?.mobile || /Android|iPhone|iPad|CrOS/i.test(userAgent)) return null
  const os = userAgentData?.platform || platform
  if (/^Win/i.test(os)) return 'windows'
  if (/Linux/i.test(os) && !/arm|aarch64/i.test(platform)) return 'linux'
  return null
}
