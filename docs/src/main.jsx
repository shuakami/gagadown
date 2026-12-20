import React, { useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { Menu } from '@base-ui/react/menu'
import { Tabs } from '@base-ui/react/tabs'
import { Dialog } from '@base-ui/react/dialog'
import { ArrowDownToLine, ArrowUpRight, Check, ChevronDown, Copy,
  Maximize2, X } from 'lucide-react'
import { repo, store, useRelease, desktopPlatform } from './release.js'
import { Transfer } from './Transfer.jsx'
import desktop from '../images/main-window.png'

const platform = desktopPlatform()
const external = { target: '_blank', rel: 'noopener noreferrer' }

function Download({ zh, release }) {
  const options = [
    ['windows', 'Windows', zh ? '安装版' : 'Installer'],
    ['portable', 'Windows', zh ? '便携版' : 'Portable'],
    ['linux', 'Linux', 'x86_64 · tar.gz'],
    ['flatpak', 'Linux', 'Flatpak'],
  ]
  const system = options.find(([key]) => key === platform)?.[1]
  const label = system
    ? (zh ? '下载 ' + system + ' 版' : 'Download for ' + system)
    : (zh ? '下载 GaGaDown' : 'Download GaGaDown')
  return (
    <Menu.Root>
      <div className="download">
        {system && <a href={release.downloads[platform]} className="download-primary">
          <ArrowDownToLine size={15}/>{label}
        </a>}
        <Menu.Trigger className="other-builds" aria-label={zh ? '选择下载版本' : 'Choose a download'}>
          {!system && <><ArrowDownToLine size={15}/>{label}</>}
          <ChevronDown size={14} strokeWidth={2.15}/>
        </Menu.Trigger>
      </div>
      <Menu.Portal>
        <Menu.Positioner align="end" sideOffset={8} className="menu-position">
          <Menu.Popup className="menu">
            {options.map(([key, os, format]) => release.downloads[key] && (
              <Menu.LinkItem className="menu-option" key={key} href={release.downloads[key]} closeOnClick>
                {os}<span>{format}</span><ArrowDownToLine size={14}/>
              </Menu.LinkItem>
            ))}
            <Menu.Separator className="divider"/>
            <Menu.LinkItem className="menu-option" href={repo + '/releases'} closeOnClick {...external}>
              {zh ? '所有版本' : 'All releases'}<ArrowUpRight size={15}/>
            </Menu.LinkItem>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  )
}

function Screenshot({ zh }) {
  const title = zh ? 'GaGaDown 主窗口与下载详情' : 'GaGaDown desktop and transfer details'
  return (
    <Dialog.Root>
      <Dialog.Trigger className="screenshot" aria-label={zh ? '放大查看软件界面' : 'Enlarge screenshot'}>
        <img src={desktop} width="1192" height="702" alt={title} />
        <span><Maximize2 size={15}/></span>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="backdrop"/>
        <Dialog.Popup className="viewer">
          <Dialog.Title className="sr-only">{title}</Dialog.Title>
          <img src={desktop} alt={title}/>
          <Dialog.Close className="close" aria-label={zh ? '关闭' : 'Close'}><X size={17}/></Dialog.Close>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

function Extensions({ zh }) {
  const [edge, setEdge] = useState(false)
  const [copied, setCopied] = useState(false)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    if (!copied) return
    const timer = setTimeout(() => setCopied(false), 1800)
    return () => clearTimeout(timer)
  }, [copied])
  async function copy() {
    try {
      await navigator.clipboard.writeText('edge://extensions')
      setCopied(true)
      setFailed(false)
    } catch { setFailed(true) }
  }
  return (
    <div className="extension">
      <div className="browsers" role="group" aria-label={zh ? '浏览器' : 'Browser'}>
        {['Chrome', 'Edge'].map(name => (
          <button key={name} aria-pressed={edge === (name === 'Edge')}
            onClick={() => setEdge(name === 'Edge')}>{name}</button>
        ))}
      </div>
      <ol>
        <li>{edge
          ? (zh ? '在桌面端打开「浏览器插件」，选择 Edge 并点击「安装插件」。' : 'Choose Edge in the desktop app’s Browser Extension tab and click Install Extension.')
          : (zh ? '从 Chrome 网上应用店添加 GaGaDown 扩展。' : 'Add GaGaDown from the Chrome Web Store.')}</li>
        {edge && <li>{zh
          ? '在 edge://extensions 开启开发人员模式。点击桌面端的「打开插件文件夹」，在 Edge 中加载该文件夹。'
          : 'Enable developer mode at edge://extensions. Choose Open Extension Folder in GaGaDown, then Load unpacked in Edge and select that folder.'}</li>}
        <li>{zh ? '复制桌面端「浏览器插件」页的配对码，粘贴到扩展弹窗中并保存。' : 'Copy the pairing code from Browser Extension in GaGaDown. Paste and save it in the extension popup.'}</li>
        <li>{zh ? '按提示授权，阅读数据处理说明并确认启用。' : 'Grant the requested permissions, review the privacy notice and enable the extension.'}</li>
      </ol>
      {edge ? <button className="inline-action" onClick={copy} aria-live="polite">
        {copied ? <Check size={14}/> : <Copy size={14}/>}
        {failed ? 'edge://extensions' : copied ? (zh ? '已复制' : 'Copied') : (zh ? '复制扩展页地址' : 'Copy extensions address')}
      </button> : <a className="inline-action" href={store} {...external}>
        {zh ? '打开 Chrome 网上应用店' : 'Chrome Web Store'} <ArrowUpRight size={15}/>
      </a>}
    </div>
  )
}

function App() {
  const zh = document.documentElement.lang === 'zh-CN'
  const [tab, setTab] = useState('demo')
  const release = useRelease()

  return <>
    <Tabs.Root value={tab} onValueChange={setTab}>
      <div className="toolbar">
        <Tabs.List className="tabs" aria-label={zh ? '产品预览' : 'Explore GaGaDown'}>
          <Tabs.Tab value="demo">{zh ? '下载演示' : 'Demo'}</Tabs.Tab>
          <Tabs.Tab value="desktop">{zh ? '软件界面' : 'Desktop'}</Tabs.Tab>
          <Tabs.Tab value="extension">{zh ? '浏览器扩展' : 'Extension'}</Tabs.Tab>
          <Tabs.Indicator className="indicator"/>
        </Tabs.List>
        <Download zh={zh} release={release}/>
      </div>
      <div className="stage">
        <Tabs.Panel value="demo" keepMounted>
          <Transfer zh={zh} active={tab === 'demo'}/>
        </Tabs.Panel>
        <Tabs.Panel value="desktop"><Screenshot zh={zh}/></Tabs.Panel>
        <Tabs.Panel value="extension"><Extensions zh={zh}/></Tabs.Panel>
      </div>
    </Tabs.Root>
    <footer>
      <a href={release.url} {...external}>{release.tag}<ArrowUpRight size={13}/></a>
      <nav aria-label={zh ? '项目链接' : 'Project links'}>
        <a href={repo} {...external}>GitHub</a>
        <a href={repo + '/issues'} {...external}>{zh ? '反馈' : 'Issues'}</a>
        <a href={repo + '/blob/main/docs/privacy-policy.md'} {...external}>{zh ? '隐私政策' : 'Privacy'}</a>
      </nav>
    </footer>
  </>
}

document.addEventListener('keydown', () => document.documentElement.dataset.input = 'keyboard')
document.addEventListener('pointerdown', () => delete document.documentElement.dataset.input, true)
createRoot(document.getElementById('root')).render(<App/>)
