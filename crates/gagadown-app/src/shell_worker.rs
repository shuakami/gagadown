//! Reuse a shell apartment between clicks without tying up a Tokio worker.
//! If a handler is still busy (for example on a network share), let the
//! caller dispatch its next request independently.
use parking_lot::Mutex;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::{WAIT_FAILED, WAIT_OBJECT_0},
    System::{
        Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        Threading::{CreateEventW, INFINITE, SetEvent},
    },
    UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
        PeekMessageW, QS_ALLINPUT, TranslateMessage, WM_QUIT,
    },
};

type Job = Box<dyn FnOnce() + Send>;

struct Slot {
    wake: OwnedHandle,
    job: Mutex<Option<Job>>,
    closed: AtomicBool,
}

pub(super) struct Worker(Arc<Slot>);

impl Worker {
    pub(super) fn new() -> Option<Self> {
        // SAFETY: private unnamed auto-reset event, owned for the lifetime of both threads.
        let wake = unsafe { CreateEventW(null(), 0, 0, null()) };
        if wake.is_null() {
            return None;
        }
        let slot = Arc::new(Slot {
            wake: unsafe { OwnedHandle::from_raw_handle(wake) },
            job: Mutex::new(None),
            closed: AtomicBool::new(false),
        });
        let worker = slot.clone();
        std::thread::Builder::new()
            .name("gagadown-shell".into())
            .spawn(move || worker.run())
            .ok()?;
        Some(Self(slot))
    }

    pub(super) fn submit(&self, job: Job) -> Result<(), Job> {
        let Some(mut slot) = self.0.job.try_lock() else {
            return Err(job);
        };
        if self.0.closed.load(Ordering::Acquire) || slot.is_some() {
            return Err(job);
        }
        *slot = Some(job);
        // SAFETY: the worker holds another reference to this event.
        if unsafe { SetEvent(self.0.wake.as_raw_handle()) } == 0 {
            return Err(slot.take().unwrap());
        }
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Wake the loop on shutdown. Never wait on a third-party shell handler.
        self.0.closed.store(true, Ordering::Release);
        unsafe {
            SetEvent(self.0.wake.as_raw_handle());
        }
    }
}

impl Slot {
    fn run(self: Arc<Self>) {
        let wake = self.wake.as_raw_handle();
        // SAFETY: all COM and message dispatch calls run on this thread.
        // The handle outlives the wait. Jobs are invoked only by this loop.
        unsafe {
            let hr = CoInitializeEx(
                null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            );
            'pump: loop {
                match MsgWaitForMultipleObjectsEx(
                    1,
                    &wake,
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                ) {
                    WAIT_FAILED => break,
                    WAIT_OBJECT_0 => {
                        // Hold the slot while executing. UI callers only ever try_lock.
                        let mut slot = self.job.lock();
                        let Some(job) = slot.take() else { break };
                        job();
                        if self.closed.load(Ordering::Acquire) {
                            break;
                        }
                    }
                    _ => {
                        let mut msg = MSG::default();
                        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                            if msg.message == WM_QUIT {
                                break 'pump;
                            }
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
            }
            self.closed.store(true, Ordering::Release);
            // A quit message or failed wait can race with an accepted job.
            if let Some(job) = self.job.lock().take() {
                job();
            }
            if hr >= 0 {
                CoUninitialize();
            }
        }
    }
}
