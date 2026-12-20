//! Native drag source for the completed downloads list on Windows.
use super::{Desktop, TaskView, tr};
use ::windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, SIZE},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject},
            Ole::{DROPEFFECT_COPY, DROPEFFECT_MOVE},
        },
        UI::{
            Input::KeyboardAndMouse::{GetCapture, GetKeyState, ReleaseCapture, VK_LBUTTON},
            Shell::{
                BHID_DataObject, CLSID_DragDropHelper, IDragSourceHelper, IShellItem,
                SHCreateItemFromParsingName, SHDRAGIMAGE, SHDoDragDrop,
            },
        },
    },
    core::{HSTRING, Result},
};
use gpui::{Context, Div, Stateful, prelude::*};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{path::Path, sync::Arc};

pub(super) fn enable(
    row: Stateful<Div>,
    task: &Arc<TaskView>,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    let desktop = cx.weak_entity();
    row.on_drag(task.clone(), move |task, _, window, cx| {
        let path = task.path.clone().expect("draggable task has a path");
        let image = desktop
            .upgrade()
            .and_then(|app| app.read(cx).file_icons.get(task.id));
        let desktop = desktop.clone();
        let handle = gpui::Window::window_handle(window);
        // OLE pumps messages, including GPUI callbacks. Start it on the UI
        // thread after the mouse callback returns, outside any App borrow.
        cx.spawn(async move |cx| {
            let Ok(Some(hwnd)) = handle.update(cx, |_, window, cx| {
                if !cx.stop_active_drag(window) {
                    return None;
                }
                let RawWindowHandle::Win32(raw) =
                    HasWindowHandle::window_handle(window).ok()?.as_raw()
                else {
                    return None;
                };
                Some(HWND(raw.hwnd.get() as _))
            }) else {
                return;
            };
            let (path, valid) = cx
                .background_executor()
                .spawn(async move {
                    let exists = path.is_file();
                    (path, exists)
                })
                .await;

            // A slow volume may have outlived this gesture.
            if unsafe { GetCapture() != hwnd || GetKeyState(VK_LBUTTON.0.into()) >= 0 } {
                return;
            }
            let _ = unsafe { ReleaseCapture() };
            let failed = valid && drag_file(hwnd, &path, image.as_deref()).is_err();
            let _ = desktop.update(cx, |app, cx| {
                if !valid {
                    app.toast(tr("文件已被移动或删除"), true);
                } else if failed {
                    app.toast(tr("无法拖出文件"), true);
                }
                // Let the normal missing-file check reflect a move. A drop
                // effect alone never authorizes us to remove the source.
                app.checked_files_at = None;
                app.refresh(cx);
            });
        })
        .detach();
        cx.new(|_| gpui::Empty)
    })
}

fn file_data(path: &Path) -> Result<IDataObject> {
    let name = HSTRING::from(path.as_os_str());
    // SAFETY: The GPUI Windows platform initializes OLE on this thread.
    // Both interfaces are owned and released here by the Windows bindings.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&name, None)?;
        item.BindToHandler(None, &BHID_DataObject)
    }
}

// The shell's generated preview can be an empty white tile. Supply the exact
// straight-alpha BGRA pixels from the list, independent of thumbnail handlers.
fn attach_drag_image(data: &IDataObject, image: &gpui::RenderImage) -> Result<()> {
    let Some(bytes) = image.as_bytes(0) else {
        return Ok(());
    };
    let size = image.size(0);
    let (cx, cy) = (size.width.0, size.height.0);
    if cx <= 0 || cy <= 0 || bytes.len() != cx as usize * cy as usize * 4 {
        return Ok(());
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: cx,
            biHeight: -cy,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the DIB has exactly one aligned 32-bit pixel per input pixel.
    // On success the shell owns the bitmap. Release it ourselves only on error.
    unsafe {
        let helper: IDragSourceHelper =
            CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)?;
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), bits.cast::<u8>(), bytes.len());
        let preview = SHDRAGIMAGE {
            sizeDragImage: SIZE { cx, cy },
            ptOffset: POINT {
                x: cx / 2,
                y: cy - 4,
            },
            hbmpDragImage: bitmap,
            crColorKey: COLORREF(u32::MAX),
        };
        if let Err(e) = helper.InitializeFromBitmap(&preview, data) {
            let _ = DeleteObject(bitmap.into());
            return Err(e);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::{
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL},
            Ole::{CF_HDROP, OleInitialize, OleUninitialize, ReleaseStgMedium},
        },
        UI::Shell::{DragQueryFileW, HDROP},
    };
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn shell_drag_keeps_the_file_path_when_attaching_an_icon() {
        let path = std::env::temp_dir().join(format!("下载 {}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"drag test").unwrap();
        let pixels = image::RgbaImage::from_pixel(64, 64, image::Rgba([30, 190, 70, 255]));
        let image = gpui::RenderImage::new([image::Frame::new(pixels)]);
        // No global clipboard or mouse input. Read back the Shell drop object.
        let actual = unsafe {
            OleInitialize(None).unwrap();
            let data = file_data(&path).unwrap();
            attach_drag_image(&data, &image).unwrap();
            let format = FORMATETC {
                cfFormat: CF_HDROP.0,
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
                ..Default::default()
            };
            let mut storage = data.GetData(&format).unwrap();
            let drop_handle = HDROP(storage.u.hGlobal.0);
            let len = DragQueryFileW(drop_handle, 0, None);
            let mut buffer = vec![0u16; len as usize + 1];
            let n = DragQueryFileW(drop_handle, 0, Some(&mut buffer));
            ReleaseStgMedium(&mut storage);
            drop(data);
            OleUninitialize();
            std::ffi::OsString::from_wide(&buffer[..n as usize])
        };
        std::fs::remove_file(&path).unwrap();
        assert_eq!(path.as_os_str(), actual);
    }
}

fn drag_file(hwnd: HWND, path: &Path, image: Option<&gpui::RenderImage>) -> Result<()> {
    let data = file_data(path)?;
    if let Some(image) = image
        && let Err(e) = attach_drag_image(&data, image)
    {
        tracing::warn!("File drag preview: {e}");
    }
    // SAFETY: The shell owns the drag source, handles Escape and modifier
    // keys, and borrows the data object only for this synchronous call.
    unsafe {
        SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE)?;
    }
    Ok(())
}
