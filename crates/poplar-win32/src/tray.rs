//! The notification-area icon and its right-click menu. Only `Window` uses this module: the
//! window owns its icon, so the icon can never outlive the window it reports to.

use std::ops::RangeInclusive;
use std::ptr;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, NOTIFY_ICON_MESSAGE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuRadioItem, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    LoadImageW, PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, HMENU, IMAGE_ICON,
    LR_DEFAULTCOLOR, MENU_ITEM_FLAGS, MF_BYCOMMAND, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, SM_CXSMICON, TPM_RIGHTBUTTON, WM_NULL,
};

use crate::window::{MenuCommand, WM_TRAY};
use crate::{dpi, os, struct_size, Error};
use poplar_core::config::Config;
use poplar_core::settings::{Choice, Group};

/// Identifies this icon among the window's icons; there is only one.
const ICON_ID: u32 = 1;

/// Length of `NOTIFYICONDATAW::szTip` in UTF-16 units, terminator included.
const TIP_LEN: usize = 128;

/// Tooltip text in the fixed buffer the shell takes, cut to fit and always terminated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Tooltip([u16; TIP_LEN]);

impl Tooltip {
    pub(super) fn new(text: &str) -> Self {
        let mut units = [0; TIP_LEN];

        // The last unit stays 0 as the terminator.
        for (slot, unit) in units[..TIP_LEN - 1].iter_mut().zip(text.encode_utf16()) {
            *slot = unit;
        }

        Self(units)
    }
}

/// The tray icon's image, loaded once from the executable's resources and destroyed on drop.
/// The shell keeps its own copy of what it was given, so this only has to live as long as
/// the icon may still be added or changed.
#[derive(Debug)]
pub(super) struct Icon(HICON);

impl Icon {
    /// Loads icon group `resource` of the executable at the small-icon size for the primary
    /// monitor's DPI, picking the closest image in the group.
    pub(super) fn load(resource: u16) -> Result<Self, Error> {
        let dpi = dpi::primary_monitor_dpi()?;

        // SAFETY: takes plain values only. A DPI the call rejects yields 0, which makes
        // LoadImageW use the image's own size instead.
        let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };

        // SAFETY: a null name asks for the executable's own module, which lives as long as
        // the process.
        let module = unsafe { GetModuleHandleW(PCWSTR::null()) }.map_err(os("GetModuleHandleW"))?;

        // MAKEINTRESOURCEW: an integer id passed in place of a name pointer.
        let name = PCWSTR(ptr::without_provenance(usize::from(resource)));

        // SAFETY: `module` is this executable, and `name` is an integer id the call never
        // dereferences. Without LR_SHARED the icon is a private copy, owned by the new value.
        let image = unsafe { LoadImageW(module, name, IMAGE_ICON, side, side, LR_DEFAULTCOLOR) }
            .map_err(os("LoadImageW"))?;

        Ok(Self(HICON(image.0)))
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: the icon was loaded by `Icon::load` without LR_SHARED, so it is ours to
        // destroy, and it is destroyed exactly once, here.
        let destroyed = unsafe { DestroyIcon(self.0) };

        // Only an invalid handle makes this fail, which ownership rules out.
        debug_assert!(destroyed.is_ok(), "DestroyIcon failed");
    }
}

/// Adds the icon for `hwnd` to the notification area, also again after Explorer restarts.
pub(super) fn add(hwnd: HWND, icon: &Icon, tooltip: Tooltip) -> Result<(), Error> {
    notify(
        hwnd,
        Some(icon),
        tooltip,
        NIM_ADD,
        "Shell_NotifyIconW(NIM_ADD)",
    )
}

pub(super) fn set_tooltip(hwnd: HWND, icon: &Icon, tooltip: Tooltip) -> Result<(), Error> {
    notify(
        hwnd,
        Some(icon),
        tooltip,
        NIM_MODIFY,
        "Shell_NotifyIconW(NIM_MODIFY)",
    )
}

pub(super) fn remove(hwnd: HWND) -> Result<(), Error> {
    notify(
        hwnd,
        None,
        Tooltip::new(""),
        NIM_DELETE,
        "Shell_NotifyIconW(NIM_DELETE)",
    )
}

/// `icon` is `None` only for `NIM_DELETE`, which ignores it.
fn notify(
    hwnd: HWND,
    icon: Option<&Icon>,
    tooltip: Tooltip,
    message: NOTIFY_ICON_MESSAGE,
    call: &'static str,
) -> Result<(), Error> {
    let (flags, icon) = match icon {
        Some(icon) => (NIF_ICON | NIF_MESSAGE | NIF_TIP, icon.0),
        None => (NIF_MESSAGE | NIF_TIP, HICON::default()),
    };

    let data = NOTIFYICONDATAW {
        cbSize: struct_size::<NOTIFYICONDATAW>(),
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: flags,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        szTip: tooltip.0,
        ..Default::default()
    };

    // SAFETY: `data` is a fully initialised local that outlives the call, and the shell only
    // reads it. A window handle that has gone stale makes the call fail, not misbehave.
    if unsafe { Shell_NotifyIconW(message, &raw const data) }.as_bool() {
        return Ok(());
    }

    // Shell_NotifyIconW does not set a last error.
    Err(Error::Os {
        call,
        source: E_FAIL.into(),
    })
}

/// Shows the menu at the cursor and returns once it closes. The chosen command is posted to
/// `hwnd` as `WM_COMMAND`. `problem`, when given, heads the menu as a disabled line;
/// `settings` puts the radio mark on the matching item of each settings submenu, and
/// `starts_with_windows` sets the check mark of that item.
///
/// The menu is built here and destroyed before returning, so nothing is kept between clicks.
/// Runs a modal message loop: the window procedure keeps running meanwhile, which is safe
/// because it only queues events.
pub(super) fn show_menu(
    hwnd: HWND,
    problem: Option<&str>,
    settings: &Config,
    starts_with_windows: bool,
) -> Result<(), Error> {
    let menu = PopupMenu::new()?;

    if let Some(problem) = problem {
        menu.append(MF_STRING | MF_GRAYED, 0, &HSTRING::from(problem))?;
        menu.append(MF_SEPARATOR, 0, &HSTRING::new())?;
    }

    for group in Group::ALL {
        menu.append_submenu(settings_submenu(group, settings)?, group.label())?;
    }

    menu.append(MF_SEPARATOR, 0, &HSTRING::new())?;

    let check = if starts_with_windows {
        MF_CHECKED
    } else {
        MF_UNCHECKED
    };

    let autostart = HSTRING::from("Start with Windows");
    menu.append(MF_STRING | check, MenuCommand::Autostart.id(), &autostart)?;
    menu.append(MF_STRING, MenuCommand::Exit.id(), &HSTRING::from("Exit"))?;

    let mut cursor = POINT::default();

    // SAFETY: `cursor` is a local, so the out pointer is valid and unaliased for the call.
    unsafe { GetCursorPos(&raw mut cursor) }.map_err(os("GetCursorPos"))?;

    // Without this the menu does not close when the user clicks elsewhere. If it fails, the
    // menu still works; it may just stay open until dismissed with Esc.
    // SAFETY: takes the handle by value and reads no memory; `Window` passes only a handle
    // it has checked is still alive.
    let _became_foreground = unsafe { SetForegroundWindow(hwnd) };

    // SAFETY: `menu` is a live menu owned here until after the call, and `hwnd` is a live
    // window of this thread. Without TPM_RETURNCMD the result only says whether it showed.
    let shown =
        unsafe { TrackPopupMenu(menu.0, TPM_RIGHTBUTTON, cursor.x, cursor.y, 0, hwnd, None) };

    if !shown.as_bool() {
        return Err(Error::last_os("TrackPopupMenu"));
    }

    // Lets the foreground switch above complete, as the TrackPopupMenu documentation asks.
    // SAFETY: posting copies the two zero parameters; no memory is shared with the receiver.
    unsafe { PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0)) }.map_err(os("PostMessageW"))
}

/// The submenu of `group`, with the radio mark on the item `settings` matches. A value set
/// by hand that no item offers leaves every item unmarked.
fn settings_submenu(group: Group, settings: &Config) -> Result<PopupMenu, Error> {
    let submenu = PopupMenu::new()?;
    let choices = group.choices();

    for &choice in choices {
        let label = HSTRING::from(choice.label());
        submenu.append(MF_STRING, MenuCommand::Setting(choice).id(), &label)?;
    }

    let id = |choice: &Choice| MenuCommand::Setting(*choice).id();

    let current = choices.iter().find(|choice| choice.is_current(settings));

    if let (Some(first), Some(last), Some(current)) = (choices.first(), choices.last(), current) {
        submenu.check_radio(id(first)..=id(last), id(current))?;
    }

    Ok(submenu)
}

/// A popup menu, destroyed on drop.
struct PopupMenu(HMENU);

impl PopupMenu {
    fn new() -> Result<Self, Error> {
        // SAFETY: takes no arguments; the returned menu is owned by the new value.
        let menu = unsafe { CreatePopupMenu() }.map_err(os("CreatePopupMenu"))?;

        Ok(Self(menu))
    }

    fn append(&self, flags: MENU_ITEM_FLAGS, id: u16, text: &HSTRING) -> Result<(), Error> {
        let text = if text.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(text.as_ptr())
        };

        // SAFETY: the menu is owned by `self` and alive; `text` is null or a NUL-terminated
        // string that outlives the call, and the menu copies it.
        unsafe { AppendMenuW(self.0, flags, usize::from(id), text) }.map_err(os("AppendMenuW"))
    }

    /// Adds `submenu` as an item labelled `label`. Once added, the submenu belongs to this
    /// menu and is destroyed with it; if adding fails, it is destroyed on its own.
    fn append_submenu(&self, submenu: Self, label: &str) -> Result<(), Error> {
        let label = HSTRING::from(label);

        // With MF_POPUP the item id is the submenu's handle.
        let handle = submenu.0 .0.addr();

        // SAFETY: both menus are owned and alive; `label` is a NUL-terminated string that
        // outlives the call, and the menu copies it.
        unsafe { AppendMenuW(self.0, MF_STRING | MF_POPUP, handle, &label) }
            .map_err(os("AppendMenuW(MF_POPUP)"))?;

        // The parent now owns the submenu: DestroyMenu on the parent destroys it too.
        std::mem::forget(submenu);

        Ok(())
    }

    /// Marks item `checked` with a radio bullet and clears the marks of the other items with
    /// ids in `range`.
    fn check_radio(&self, range: RangeInclusive<u16>, checked: u16) -> Result<(), Error> {
        let (first, last) = range.into_inner();

        // SAFETY: the menu is owned by `self` and alive; the call takes plain values only.
        unsafe {
            CheckMenuRadioItem(
                self.0,
                u32::from(first),
                u32::from(last),
                u32::from(checked),
                MF_BYCOMMAND.0,
            )
        }
        .map_err(os("CheckMenuRadioItem"))
    }
}

impl Drop for PopupMenu {
    fn drop(&mut self) {
        // SAFETY: the menu was created by `PopupMenu::new`, is no longer shown, and is
        // destroyed exactly once, here.
        let destroyed = unsafe { DestroyMenu(self.0) };

        // Only an invalid handle makes this fail, which ownership rules out.
        debug_assert!(destroyed.is_ok(), "DestroyMenu failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_is_cut_and_stays_terminated() {
        let tooltip = Tooltip::new(&"x".repeat(300));

        assert_eq!(tooltip.0[TIP_LEN - 2], u16::from(b'x'));
        assert_eq!(tooltip.0[TIP_LEN - 1], 0);
    }

    #[test]
    fn short_tooltip_is_padded_with_terminators() {
        let tooltip = Tooltip::new("ok");

        assert_eq!(&tooltip.0[..3], &[u16::from(b'o'), u16::from(b'k'), 0]);
        assert!(tooltip.0[3..].iter().all(|&unit| unit == 0));
    }
}
