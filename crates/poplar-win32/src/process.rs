use std::io::Write as _;

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

use crate::{os, Error};
use poplar_core::product::DISPLAY_NAME;

#[derive(Debug)]
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    pub fn acquire() -> Result<Option<Self>, Error> {
        // SAFETY: the name is a static NUL-terminated string the call only reads; `None` asks
        // for default security. The returned handle is owned by `SingleInstance` below.
        let mutex = unsafe { CreateMutexW(None, true, w!("Local\\poplar-watch-single-instance")) }
            .map_err(os("CreateMutexW"))?;

        let instance = Self(mutex);

        // SAFETY: takes no arguments and reads only this thread's last-error value, which
        // CreateMutexW just set, since nothing ran in between.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Ok(None);
        }

        Ok(Some(instance))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `acquire`, is owned by `self`, and is closed exactly
        // once, here.
        let closed = unsafe { CloseHandle(self.0) };

        debug_assert!(closed.is_ok(), "CloseHandle failed");
    }
}

pub fn restrict_dll_search() -> Result<(), Error> {
    // SAFETY: takes a flag value only.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(os("SetDefaultDllDirectories"))
}

pub fn trim_working_set() -> Result<(), Error> {
    // SAFETY: no preconditions; the pseudo handle needs no closing.
    let process = unsafe { GetCurrentProcess() };

    // SAFETY: the handle refers to this process; (-1, -1) asks for the working set to be
    // emptied.
    unsafe { SetProcessWorkingSetSize(process, usize::MAX, usize::MAX) }
        .map_err(os("SetProcessWorkingSetSize"))
}

pub fn report_fatal(message: &str) {
    // SAFETY: no pointers. Succeeds only when the parent process has a console.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok() {
        let mut stderr = std::io::stderr();

        if writeln!(stderr, "poplar-watch: {message}").is_ok() {
            return;
        }
    }

    let text = HSTRING::from(message);
    let title = HSTRING::from(DISPLAY_NAME);

    // SAFETY: both strings are NUL-terminated and outlive the call. The result is the button
    // pressed, which has only one choice.
    unsafe { MessageBoxW(HWND::default(), &text, &title, MB_OK | MB_ICONERROR) };
}
