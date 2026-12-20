use super::{Desktop, Signal};
use std::{io, path::Path};

impl Desktop {
    pub(super) fn open_path(&self, path: &Path) {
        self.dispatch_shell(path, open, None);
    }

    pub(super) fn reveal(&self, path: &Path) {
        self.dispatch_shell(path, reveal, None);
    }

    pub(super) fn reveal_detail(&self, id: uuid::Uuid, path: &Path, select: bool) {
        self.dispatch_shell(path, if select { reveal } else { open }, Some(id));
    }

    // Shell handlers may pump native messages. Running them inside a GPUI input
    // callback can re-enter App::update while the app is already mutably borrowed.
    fn dispatch_shell(&self, path: &Path, action: fn(&Path) -> io::Result<()>, detail: Option<uuid::Uuid>) {
        let target = path.to_owned();
        let tx = self.tx.clone();
        let job = move || {
            if let Err(error) = action(&target) {
                let _ = tx.try_send(Signal::OpenFailed(error));
            } else if let Some(id) = detail {
                let _ = tx.try_send(Signal::LocationOpened(id));
            }
        };
        #[cfg(windows)]
        if let Some(worker) = self.shell_worker.as_ref() {
            if let Err(job) = worker.submit(Box::new(job)) {
                self.rt.spawn_blocking(job);
            }
            return;
        }
        self.rt.spawn_blocking(job);
    }
}

#[cfg(windows)]
fn open(path: &Path) -> io::Result<()> {
    shell_action(path, false)
}

#[cfg(windows)]
fn shell_action(path: &Path, select: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        },
        UI::{
            Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };

    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // Wait for dispatch even on fallback threads without a message loop.
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpFile: file.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: file stays live for the call and each successful COM init is
    // balanced on this same thread, including when ShellExecuteExW fails.
    unsafe {
        let hr = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        if hr < 0 {
            return Err(io::Error::other(format!("COM: {hr:#x}")));
        }
        if select {
            use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
            let item = ILCreateFromPathW(file.as_ptr());
            if !item.is_null() {
                // With zero children the Shell selects the absolute item in its parent.
                let result = SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0);
                ILFree(item);
                CoUninitialize();
                return if result >= 0 { Ok(()) } else { Err(io::Error::other(format!("Shell: {result:#x}"))) };
            }
            CoUninitialize();
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        let result = if ShellExecuteExW(&mut info) == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        };
        CoUninitialize();
        result
    }
}

#[cfg(not(windows))]
fn open(path: &Path) -> io::Result<()> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()?
        .wait()?;
    Ok(())
}

fn reveal(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if shell_action(path, true).is_ok() {
            return Ok(());
        }
        if path.exists() {
            std::process::Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{}\"", path.display()))
                .spawn()?;
            return Ok(());
        }
    }
    #[cfg(not(windows))]
    if path.is_dir() {
        return open(path);
    }
    open(path.parent().unwrap_or(path))
}
