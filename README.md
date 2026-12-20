<div align="center">

# GaGaDown

适用于 Windows 和 Linux 的桌面下载器

**[下载最新版][get]**　　[浏览器插件](#浏览器插件)　　[反馈问题][issues]　　[隐私政策](docs/privacy-policy.md)

[![GaGaDown 下载列表、实时速度曲线与任务详情](docs/images/banner.png)][get]

</div>

复制一个链接，或把多条链接一起粘贴到主窗口。下载开始后，可以收起窗口，在小窗里看进度、暂停或继续。

## 安装

在 [最新版本的 Assets 列表][get] 中选择与你的系统对应的文件。下表中的 `*` 代表版本号。

| 平台 | 下载文件 | 使用方式 |
| --- | --- | --- |
| Windows | `GagaDown-Setup-*.exe` | 运行安装程序 |
| Windows 便携版 | `GagaDown-*-portable.exe` | 直接运行 |
| Linux x86_64 | `GagaDown-*-linux-x86_64.tar.gz` | 解压后运行 `GagaDown` |
| Flatpak 预览版 | `GagaDown-*-linux-x86_64.flatpak` | 按下方说明安装 |

<details>
<summary>Linux 启动命令与显示设置</summary>

需要支持 Vulkan 或 OpenGL 的显卡驱动。默认使用 X11 或 XWayland，可在设置中切换到原生 Wayland。

```bash
tar xzf GagaDown-*-linux-x86_64.tar.gz
cd GagaDown-*-linux-x86_64
./GagaDown
```

若选择 Flatpak 包，请在下载目录运行以下命令。应用默认可访问系统下载目录，其他目录可通过系统文件选择器授权。

```bash
flatpak install --user ./GagaDown-*-linux-x86_64.flatpak
flatpak run io.github.shuakami.GaGaDown
```

</details>

## 下载与文件管理

- **分段下载**　服务器支持范围请求时，GaGaDown 会按实测速度调整连接数，空闲连接可以分担还没下完的慢速分段。
- **线路选择**　在可用的直连和代理线路之间测速，记住不同站点的表现。续传时按已写入磁盘的进度恢复，并用 `If-Range` 校验可用的资源标识。
- **任务详情**　选中文件，查看接收量、写入量、平均速度、服务器和保存位置。下载失败时，可以重试或展开诊断详情并复制报告。
- **拖出文件**　在 Windows 上可将下载完成的文件直接拖到资源管理器。按住 Ctrl 复制，按住 Shift 移动。

<details>
<summary>查看主窗口、下载小窗和首次启动界面</summary>

![下载列表与任务详情](docs/images/main-window.png)

![下载进度小窗](docs/images/progress-popup.png)

![首次启动时的链接输入框](docs/images/welcome.png)

</details>

## 浏览器插件

打开桌面端的「浏览器插件」页，选择你的浏览器。未启用插件时，仍可直接粘贴链接下载。

**Chrome**　从 [Chrome 网上应用店][chrome] 添加 GaGaDown。如果安装过手动加载的版本，请先停用旧版，避免两份插件同时接管下载。

**Edge**　点击「安装插件」，在 `edge://extensions` 打开「开发人员模式」。回到桌面端点击「打开插件文件夹」复制路径，再在 Edge 里选择「加载解压缩的扩展」，粘贴路径并选定文件夹。

1. 在桌面端点击「复制配对码」，只将它粘贴到 GaGaDown 扩展弹窗中。
2. 点击「保存配对码」，按提示授权浏览器权限。如果弹窗自动关闭，重新打开即可继续。
3. 阅读数据处理说明，确认同意后点击「同意并启用」。桌面端未运行时，浏览器会继续处理下载。

<details>
<summary>查看插件安装页</summary>

![浏览器选择、配对和安装步骤](docs/images/browser-extension.png)

</details>

## 命令行与开发

```bash
gagadown-cli get <URL> [--dir DIR] [--max-connections N] [--proxy URL] [--direct-only] [--sha256 HEX]
gagadown-cli serve
gagadown-cli proxies
```

<details>
<summary>从源码构建</summary>

GPUI 0.3.0 需要 Rust 1.100 或更新版本。Flatpak 构建使用清单中固定的 Rust 1.100.0。

```bash
# Linux (Ubuntu)
sudo apt install pkg-config libdbus-1-dev libxkbcommon-dev libxkbcommon-x11-dev libfontconfig1-dev libx11-xcb-dev libwayland-dev
cargo build --release -p gagadown-app -p gagadown-cli

# Windows（在 Windows 的 Git Bash 中运行，需要 MSVC、Windows SDK 的 fxc.exe、NSIS 和 7-Zip）
bash tools/package.sh
```

| 目录 | 内容 |
| --- | --- |
| `crates/gagadown-core` | 下载引擎、线路选择、任务管理、本地 API |
| `crates/gagadown-app` | 桌面程序（GPUI 0.3.0，Windows DirectWrite / D3D11，Linux wgpu） |
| `crates/gagadown-cli` | 命令行 |
| `extension` | 浏览器插件（Chrome / Edge，MV3） |

本地构建 Flatpak 需要 `flatpak-builder` 和名为 `flathub` 的远程源。修改 Rust 依赖后，请根据 `Cargo.lock` 重新生成 `packaging/flatpak/cargo-sources.json`。

```bash
flatpak-builder --user --install-deps-from=flathub --install --force-clean \
  target/flatpak-build packaging/flatpak/io.github.shuakami.GaGaDown.yml
flatpak run io.github.shuakami.GaGaDown
```

</details>

<details>
<summary>排查窗口或托盘问题</summary>

先退出已有实例，再设置 `GAGADOWN_UI_TRACE=1` 启动。每次启用都会重建 `ui-debug.log`，请先保存需要的旧日志。复现时记下操作和时间点，方便对照窗口创建和渲染记录。

```bash
# Flatpak
flatpak run --env=GAGADOWN_UI_TRACE=1 io.github.shuakami.GaGaDown
# Flatpak 日志位于 ~/.var/app/io.github.shuakami.GaGaDown/data/gagadown/ui-debug.log
# 本地构建（Linux 默认即 X11/XWayland；调试原生 Wayland 可加 GAGADOWN_FORCE_WAYLAND=1）
GAGADOWN_UI_TRACE=1 ./target/release/GagaDown
# 本地日志位于 $XDG_DATA_HOME/gagadown/ui-debug.log（通常为 ~/.local/share/gagadown/ui-debug.log）
```

</details>

## 许可

项目代码采用 [GPL-3.0](LICENSE)。字体与图标的许可见 [Inter](assets/Inter-OFL.txt)、[Jiggicons](assets/icons/jiggicons/LICENSE.md)、[Wonder Icons](assets/icons/wonder/LICENSE.md) 和 [flag-icons](assets/flags/LICENSE)。

[get]: https://github.com/shuakami/gagadown/releases/latest
[issues]: https://github.com/shuakami/gagadown/issues
[chrome]: https://chromewebstore.google.com/detail/dchaceihdgmmblaalchfafmnalhjpiip
