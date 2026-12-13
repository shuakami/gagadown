use super::{Desktop, Signal};
use std::{io, path::Path};

impl Desktop {
    pub(super) fn open_path(&self, path: &Path) {
        self.dispatch_shell(path, open);
    }

    pub(super) fn reveal(&self, path: &Path) {
        self.dispatch_shell(path, reveal);
    }

    // Shell handlers may pump native messages. Running them inside a GPUI input
    // callback can re-enter App::update while the app is already mutably borrowed.
    fn dispatch_shell(&self, path: &Path, action: fn(&Path) -> io::Result<()>) {
        let target = path.to_owned();
        let tx = self.tx.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("gagadown-shell".into())
            .spawn(move || {
                if let Err(error) = action(&target) {
                    let _ = tx.try_send(Signal::OpenFailed(error));
                }
            })
        {
            let _ = self.tx.try_send(Signal::OpenFailed(error));
        }
    }
}

#[cfg(windows)]
fn open(path: &Path) -> io::Result<()> {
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
    // The dedicated STA has no message loop. Wait for the shell to dispatch
    // the request before tearing down COM, not for the player to exit.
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
