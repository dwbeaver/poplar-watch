//! The notification-area icon and its right-click menu. Only `Window` uses this module: the
//! window owns its icon, so the icon can never outlive the window it reports to.
//!
//! Every change of the icon is a synchronous call into Explorer, which costs both processes
//! time and blocks while Explorer hangs. So only what differs from what Explorer already
//! shows is sent, and after a failure nothing is until the next `TrayIcon::update`.

use std::ops::RangeInclusive;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuRadioItem, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW,
    SetForegroundWindow, TrackPopupMenu, HMENU, MENU_ITEM_FLAGS, MF_BYCOMMAND, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SM_CXSMICON, TPM_RIGHTBUTTON,
    WM_NULL,
};

use crate::icon::Icon;
use crate::window::{MenuCommand, WM_TRAY};
use crate::{dpi, os, struct_size, Error};
use poplar_core::config::Config;
use poplar_core::mascot::icon;
use poplar_core::mascot::state::Pose;
use poplar_core::settings::{Choice, Group};

/// Identifies this icon among the window's icons; there is only one.
const ICON_ID: u32 = 1;

/// Length of `NOTIFYICONDATAW::szTip` in UTF-16 units, terminator included.
const TIP_LEN: usize = 128;

/// Tooltip text in the fixed buffer the shell takes, cut to fit and always terminated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tooltip([u16; TIP_LEN]);

impl Tooltip {
    fn new(text: &str) -> Self {
        let mut units = [0; TIP_LEN];

        // The last unit stays 0 as the terminator.
        for (slot, unit) in units[..TIP_LEN - 1].iter_mut().zip(text.encode_utf16()) {
            *slot = unit;
        }

        Self(units)
    }
}

/// What the tray icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Content {
    pose: Pose,
    tooltip: Tooltip,
}

impl Content {
    /// The parts to send so that an icon showing `self` shows `wanted`.
    fn changes_to(&self, wanted: &Self) -> NOTIFY_ICON_DATA_FLAGS {
        let mut changes = NOTIFY_ICON_DATA_FLAGS::default();

        if self.pose != wanted.pose {
            changes |= NIF_ICON;
        }

        if self.tooltip != wanted.tooltip {
            changes |= NIF_TIP;
        }

        changes
    }
}

/// The tray icon: the beaver in the mascot's current pose, and a tooltip.
#[derive(Debug)]
pub(super) struct TrayIcon {
    /// The image of every pose, at the pose's index. The shell keeps its own copy of the one
    /// it was given last.
    images: Vec<Icon>,
    /// What the shell last accepted. `None` until the icon is added, and after a failed call,
    /// when there is no telling what it shows or whether it is still there.
    shown: Option<Content>,
}

impl TrayIcon {
    /// Paints the images at the small-icon size for the primary monitor's DPI. The icon
    /// itself appears with `add`.
    pub(super) fn new() -> Result<Self, Error> {
        let side = small_icon_side()?;

        let images = Pose::ALL
            .into_iter()
            .map(|pose| Icon::new(&icon::paint(pose, side)))
            .collect::<Result<_, _>>()?;

        Ok(Self {
            images,
            shown: None,
        })
    }

    /// Adds the icon for `hwnd` to the notification area, also again after Explorer restarts.
    pub(super) fn add(&mut self, hwnd: HWND, pose: Pose, tooltip: &str) -> Result<(), Error> {
        let content = Content {
            pose,
            tooltip: Tooltip::new(tooltip),
        };

        self.send(hwnd, NIM_ADD, NIF_ICON | NIF_MESSAGE | NIF_TIP, &content)
    }

    /// Brings the icon up to date. After a failure this is what tries again, with everything
    /// the icon shows, so success means the shell shows just this.
    pub(super) fn update(&mut self, hwnd: HWND, pose: Pose, tooltip: &str) -> Result<(), Error> {
        let wanted = Content {
            pose,
            tooltip: Tooltip::new(tooltip),
        };

        self.show(hwnd, &wanted)
    }

    /// Changes the image alone. Does nothing until the icon is added, or after a failure.
    pub(super) fn set_pose(&mut self, hwnd: HWND, pose: Pose) -> Result<(), Error> {
        let Some(shown) = self.shown else {
            return Ok(());
        };

        self.show(hwnd, &Content { pose, ..shown })
    }

    /// Changes the tooltip alone. Does nothing until the icon is added, or after a failure.
    pub(super) fn set_tooltip(&mut self, hwnd: HWND, tooltip: &str) -> Result<(), Error> {
        let Some(shown) = self.shown else {
            return Ok(());
        };

        let tooltip = Tooltip::new(tooltip);

        self.show(hwnd, &Content { tooltip, ..shown })
    }

    /// Sends what the shell does not show yet of `wanted`, if anything.
    fn show(&mut self, hwnd: HWND, wanted: &Content) -> Result<(), Error> {
        let changes = match &self.shown {
            Some(shown) => shown.changes_to(wanted),
            None => NIF_ICON | NIF_TIP,
        };

        if changes == NOTIFY_ICON_DATA_FLAGS::default() {
            return Ok(());
        }

        self.send(hwnd, NIM_MODIFY, changes, wanted)
    }

    /// Sends the parts of `content` that `flags` names, and remembers whether the shell now
    /// shows it.
    fn send(
        &mut self,
        hwnd: HWND,
        message: NOTIFY_ICON_MESSAGE,
        flags: NOTIFY_ICON_DATA_FLAGS,
        content: &Content,
    ) -> Result<(), Error> {
        let data = NOTIFYICONDATAW {
            uFlags: flags,
            uCallbackMessage: WM_TRAY,
            hIcon: self.images[content.pose.index()].handle(),
            szTip: content.tooltip.0,
            ..identified(hwnd)
        };

        let sent = notify(message, &data);
        self.shown = sent.is_ok().then_some(*content);

        sent
    }
}

/// Side of a small icon on the primary monitor, in pixels.
fn small_icon_side() -> Result<usize, Error> {
    const CALL: &str = "GetSystemMetricsForDpi";

    let dpi = dpi::primary_monitor_dpi()?;

    // SAFETY: takes plain values only.
    let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };

    if side == 0 {
        return Err(Error::last_os(CALL));
    }

    usize::try_from(side).map_err(|source| Error::Oversized { call: CALL, source })
}

/// Takes the icon of `hwnd` out of the notification area.
pub(super) fn remove(hwnd: HWND) -> Result<(), Error> {
    notify(NIM_DELETE, &identified(hwnd))
}

/// Notification data that names the icon of `hwnd` and nothing else.
fn identified(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: struct_size::<NOTIFYICONDATAW>(),
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn notify(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> Result<(), Error> {
    // SAFETY: `data` is a fully initialised structure that outlives the call, and the shell
    // only reads it. A window or icon handle that has gone stale makes the call fail, not
    // misbehave.
    if unsafe { Shell_NotifyIconW(message, data) }.as_bool() {
        return Ok(());
    }

    let call = match message {
        NIM_ADD => "Shell_NotifyIconW(NIM_ADD)",
        NIM_MODIFY => "Shell_NotifyIconW(NIM_MODIFY)",
        NIM_DELETE => "Shell_NotifyIconW(NIM_DELETE)",
        _ => "Shell_NotifyIconW",
    };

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

    fn content(pose: Pose, tooltip: &str) -> Content {
        Content {
            pose,
            tooltip: Tooltip::new(tooltip),
        }
    }

    #[test]
    fn only_what_changed_is_sent() {
        let shown = content(Pose::Gulp, "CPU 1%");

        let flags = |pose, tooltip| shown.changes_to(&content(pose, tooltip));

        assert_eq!(flags(Pose::Gulp, "CPU 1%"), NOTIFY_ICON_DATA_FLAGS(0));
        assert_eq!(flags(Pose::Reach, "CPU 1%"), NIF_ICON);
        assert_eq!(flags(Pose::Gulp, "CPU 2%"), NIF_TIP);
        assert_eq!(flags(Pose::Reach, "CPU 2%"), NIF_ICON | NIF_TIP);
    }

    #[test]
    fn after_a_failure_only_an_update_calls_the_shell_again() -> Result<(), Error> {
        // The shell has no icon of a null window, so every call that reaches it fails.
        let nobody = HWND::default();
        let refused = |outcome| matches!(outcome, Err(Error::Os { .. }));

        let mut tray = TrayIcon::new()?;
        tray.shown = Some(content(Pose::Gulp, "a"));

        // Nothing changes, so nothing is sent.
        tray.set_pose(nobody, Pose::Gulp)?;
        assert!(refused(tray.set_pose(nobody, Pose::Reach)));

        tray.set_pose(nobody, Pose::Lift)?;
        tray.set_tooltip(nobody, "b")?;
        assert!(refused(tray.update(nobody, Pose::Lift, "b")));

        Ok(())
    }

    #[test]
    fn nothing_is_sent_before_the_icon_is_added() -> Result<(), Error> {
        let mut tray = TrayIcon::new()?;

        tray.set_pose(HWND::default(), Pose::Reach)?;

        tray.set_tooltip(HWND::default(), "b")
    }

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
