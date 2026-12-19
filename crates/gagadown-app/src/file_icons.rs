//! Windows Shell file associations. All Shell and GDI work stays off the UI thread.
use super::*;
use gpui::RenderImage;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
    System::{
        Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        Environment::ExpandEnvironmentStringsW,
    },
    UI::{
        Shell::*,
        WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON, PrivateExtractIconsW},
    },
};

#[derive(Default)]
pub(super) struct FileIcons {
    keys: HashMap<Uuid, PathBuf>,
    images: HashMap<PathBuf, Option<Arc<RenderImage>>>,
    loading: bool,
}

impl FileIcons {
    pub(super) fn get(&self, id: Uuid) -> Option<Arc<RenderImage>> {
        self.images.get(self.keys.get(&id)?)?.clone()
    }
}

// A synthetic basename lets the Shell resolve even missing and unfinished files.
// Only local application/icon files have meaningful per-file icons. Never ask
// the Shell to resolve downloaded shortcuts or network paths.
fn icon_key(name: &str, path: Option<&Path>) -> Option<PathBuf> {
    let ext = Path::new(name).extension()?.to_str()?;
    if ext.is_empty()
        || ext.len() > 32
        || !ext
            .chars()
            .all(|c| c.is_alphanumeric() || "+-_".contains(c))
    {
        return None;
    }
    let ext = ext.to_ascii_lowercase();
    if matches!(ext.as_str(), "exe" | "ico")
        && let Some(path) = path
        && path.is_absolute()
        && matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(&ext))
    {
        return Some(path.to_owned());
    }
    Some(format!("file.{ext}").into())
}

impl Desktop {
    pub(super) fn sync_file_icons(&mut self, cx: &mut Context<Self>) {
        let cache = &mut self.file_icons;
        cache.keys.clear();
        let items = self
            .views
            .iter()
            .map(|v| {
                let path = if v.status == Status::Completed && !v.file_missing {
                    v.path.as_deref()
                } else {
                    None
                };
                (v.id, v.filename.as_str(), path)
            })
            .chain(
                self.deleted
                    .iter()
                    .filter(|_| self.page == Page::Trash)
                    .map(|d| (d.rec.id, d.rec.filename.as_str(), None)),
            );
        let mut pending = Vec::new();
        let mut live = HashSet::new();
        for (id, name, path) in items {
            let Some(key) = icon_key(name, path) else {
                continue;
            };
            if live.len() >= 256 && !live.contains(&key) {
                continue;
            }
            if live.insert(key.clone())
                && !cache.loading
                && !cache.images.contains_key(&key)
                && pending.len() < 16
            {
                pending.push(key.clone());
            }
            cache.keys.insert(id, key);
        }
        cache.images.retain(|key, image| {
            if live.contains(key) {
                return true;
            }
            if let Some(image) = image.take() {
                cx.drop_image(image, None);
            }
            false
        });
        if pending.is_empty() {
            return;
        }
        cache.loading = true;
        let read = self.rt.spawn_blocking(move || {
            // Balance every successful COM initialization on this worker.
            let hr = unsafe {
                CoInitializeEx(
                    null(),
                    (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
                )
            };
            let images = pending
                .into_iter()
                .map(|key| {
                    let image = if hr >= 0 { load_icon(&key) } else { None };
                    (key, image)
                })
                .collect::<Vec<_>>();
            if hr >= 0 {
                unsafe { CoUninitialize() };
            }
            images
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |app, cx| {
                app.file_icons.loading = false;
                if let Ok(images) = result {
                    app.file_icons.images.extend(images);
                    app.sync_file_icons(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

const SIZE: i32 = 64;

fn load_icon(key: &Path) -> Option<Arc<RenderImage>> {
    let wide: Vec<u16> = key.as_os_str().encode_wide().chain([0]).collect();
    let mut info = SHFILEINFOW::default();
    let len = size_of::<SHFILEINFOW>() as u32;
    let flags = if key.is_absolute() {
        0
    } else {
        SHGFI_USEFILEATTRIBUTES
    };
    let mut icon = null_mut();
    // SAFETY: wide is terminated and both output buffers remain live. Extract
    // from the registered resource first to avoid enlarging a 16/32 px icon.
    unsafe {
        if SHGetFileInfoW(
            wide.as_ptr(),
            FILE_ATTRIBUTE_NORMAL,
            &mut info,
            len,
            flags | SHGFI_ICONLOCATION,
        ) != 0
            && info.szDisplayName[0] != 0
        {
            let mut source = [0u16; 1024];
            let n = ExpandEnvironmentStringsW(
                info.szDisplayName.as_ptr(),
                source.as_mut_ptr(),
                source.len() as u32,
            );
            if n > 0 && n as usize <= source.len() {
                PrivateExtractIconsW(
                    source.as_ptr(),
                    info.iIcon,
                    SIZE,
                    SIZE,
                    &mut icon,
                    null_mut(),
                    1,
                    0,
                );
            }
        }
        if icon.is_null() {
            if SHGetFileInfoW(
                wide.as_ptr(),
                FILE_ATTRIBUTE_NORMAL,
                &mut info,
                len,
                flags | SHGFI_ICON | SHGFI_LARGEICON,
            ) == 0
                || info.hIcon.is_null()
            {
                return None;
            }
            icon = info.hIcon;
        }
        let image = rasterize(icon);
        DestroyIcon(icon);
        image.map(Arc::new)
    }
}

fn rasterize(icon: HICON) -> Option<RenderImage> {
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: SIZE,
        biHeight: -SIZE,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
    };
    // SAFETY: the top-down 32-bit DIB owns SIZE * SIZE * 4 bytes, copied
    // before restoring the DC and releasing the bitmap.
    let mut pixels = unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        let len = (SIZE * SIZE * 4) as usize;
        bits.cast::<u8>().write_bytes(0, len);
        let ok = DrawIconEx(dc, 0, 0, icon, SIZE, SIZE, 0, null_mut(), DI_NORMAL);
        GdiFlush();
        let data = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        if ok == 0 {
            return None;
        }
        data
    };
    // DrawIconEx blends onto transparent black. GPUI expects straight BGRA.
    if pixels.chunks_exact(4).all(|px| px[3] == 0) {
        return None;
    }
    for px in pixels.chunks_exact_mut(4) {
        let alpha = px[3] as u32;
        if (1..255).contains(&alpha) {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    let data = image::RgbaImage::from_raw(SIZE as u32, SIZE as u32, pixels)?;
    Some(RenderImage::new([image::Frame::new(data)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_associations_share_keys_without_following_shortcuts_or_shares() {
        assert_eq!(icon_key("report.PPTX", None), Some("file.pptx".into()));
        assert_eq!(icon_key("slides.pptx", None), icon_key("report.PPTX", None));
        assert_eq!(
            icon_key("launch.lnk", Some(Path::new(r"C:\dir\launch.lnk"))),
            Some("file.lnk".into())
        );
        assert_eq!(
            icon_key("app.exe", Some(Path::new(r"\\server\dir\app.exe"))),
            Some("file.exe".into())
        );
        let local = Path::new(r"C:\dir\app.exe");
        assert_eq!(icon_key("app.exe", Some(local)).as_deref(), Some(local));
        assert_eq!(icon_key("no-extension", None), None);
    }
}
