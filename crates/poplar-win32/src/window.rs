//! The widget's window: a layered, click-through popup kept at the bottom of the z-order,
//! and the message loop that turns its messages into `Event`s.
//!
//! The window procedure never touches application state. It only appends to a queue the
//! window owns, and the application takes events from `Window::next_event`, outside any
//! window procedure call. A window procedure can run again while an earlier call is still on
//! the stack (the tray menu's modal loop dispatches timer messages, and many calls send
//! messages synchronously), and with this split that can never create a second `&mut` to
//! the application: it only queues another event.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::ptr::{self, NonNull};
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage,
    UpdateLayeredWindow, CREATESTRUCTW, GWLP_USERDATA, HWND_BOTTOM, MSG, SPI_GETWORKAREA,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    ULW_ALPHA, WINDOWPOS, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_NCCREATE, WM_NCDESTROY, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER,
    WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::surface::Surface;
use crate::tray::{self, TrayIcon};
use crate::{dpi, os, struct_size, Error};
use poplar_core::config::Config;
use poplar_core::layout::ScreenRect;
use poplar_core::mascot::state::Pose;
use poplar_core::product::DISPLAY_NAME;
use poplar_core::settings::{Choice, Group};

const CLASS_NAME: PCWSTR = w!("PoplarWatchWidget");

/// Callback message the tray icon sends to the window.
pub(super) const WM_TRAY: u32 = WM_APP + 1;

/// Shortest timer period Windows honours (`USER_TIMER_MINIMUM`).
const MIN_TIMER: Duration = Duration::from_millis(10);

/// Something the application should react to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Timer(Timer),
    /// The tray icon was right-clicked.
    TrayMenu,
    Menu(MenuCommand),
    /// Resolution, DPI or work area may have changed.
    DisplayChanged,
    /// Explorer restarted and tray icons must be added again.
    TaskbarCreated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timer {
    /// Read the counters and redraw the HUD.
    Sample,
    /// Advance the mascot animation.
    Frame,
}

impl Timer {
    fn id(self) -> usize {
        match self {
            Self::Sample => 1,
            Self::Frame => 2,
        }
    }

    fn from_id(id: usize) -> Option<Self> {
        [Self::Sample, Self::Frame]
            .into_iter()
            .find(|timer| timer.id() == id)
    }
}

/// Tray menu commands. They arrive as `WM_COMMAND` with the id in the low word of `wParam`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    /// Toggle "Start with Windows".
    Autostart,
    Exit,
    /// An item of one of the settings submenus.
    Setting(Choice),
}

/// Ids of a settings submenu start here, plus the item's place in its group. Each group
/// leaves room for `SETTING_GROUP_SPAN` items.
const SETTING_IDS_FROM: u16 = 100;
const SETTING_GROUP_SPAN: u16 = 20;

impl MenuCommand {
    /// Ids already in use keep their number, so a command posted from outside (a script,
    /// a test) keeps meaning the same thing. Id 1 was "Reload config" and stays unused.
    pub(super) fn id(self) -> u16 {
        match self {
            Self::Exit => 2,
            Self::Autostart => 3,
            Self::Setting(choice) => setting_id(choice),
        }
    }

    fn from_id(id: u16) -> Option<Self> {
        let settings = Group::ALL
            .into_iter()
            .flat_map(|group| group.choices().iter().copied().map(Self::Setting));

        [Self::Autostart, Self::Exit]
            .into_iter()
            .chain(settings)
            .find(|command| command.id() == id)
    }
}

fn setting_id(choice: Choice) -> u16 {
    let group = choice.group();

    let group_index = match group {
        Group::Position => 0,
        Group::Interval => 1,
        Group::Color => 2,
    };

    // Every choice is listed in its own group, so the 0 fallback is never taken.
    let place = group
        .choices()
        .iter()
        .position(|item| *item == choice)
        .and_then(|place| u16::try_from(place).ok())
        .unwrap_or_default();

    SETTING_IDS_FROM + group_index * SETTING_GROUP_SPAN + place
}

/// The only state the window procedure touches. It is reached through shared references
/// only, and no borrow of `events` is held across a call out of this module.
#[derive(Debug)]
struct Inbox {
    events: RefCell<VecDeque<Event>>,
    /// Registered message id of `TaskbarCreated`; `None` if registering it failed.
    taskbar_created: Option<NonZeroU32>,
    /// Set once the window has been destroyed, by `Window::drop` or by the system.
    destroyed: Cell<bool>,
}

impl Inbox {
    /// Queues an event unless an identical one is already waiting: two pending timer ticks
    /// or two clicks on Exit mean the same as one.
    fn push(&self, event: Event) {
        let mut events = self.events.borrow_mut();

        if !events.contains(&event) {
            events.push_back(event);
        }
    }

    fn pop(&self) -> Option<Event> {
        self.events.borrow_mut().pop_front()
    }
}

/// `AC_SRC_OVER` and `AC_SRC_ALPHA` as the byte fields of `BLENDFUNCTION` take them.
const AC_SRC_OVER_BYTE: u8 = low_byte(AC_SRC_OVER);
const AC_SRC_ALPHA_BYTE: u8 = low_byte(AC_SRC_ALPHA);

const fn low_byte(value: u32) -> u8 {
    value.to_le_bytes()[0]
}

/// The widget window and its tray icon. The icon is removed when the window is destroyed,
/// by drop or by the system, and the window is destroyed on drop.
#[derive(Debug)]
pub struct Window {
    hwnd: HWND,
    /// A leaked `Box<Inbox>`, freed in `Drop` once the window is gone. Held as a raw pointer
    /// rather than a `Box` so that moving `Window` never asserts unique access to the inbox
    /// while the window procedure holds the same address.
    inbox: NonNull<Inbox>,
    /// The tray icon and its images. Fields drop after `Window::drop` has destroyed the
    /// window, which removes the icon from the notification area, so no image is ever
    /// destroyed while the shell uses it.
    tray_icon: TrayIcon,
}

impl Window {
    /// Creates the window, hidden and empty, and paints the tray icon's images.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn create() -> Result<Self, Error> {
        // Painted before the window exists, so a failure leaves no window behind.
        let tray_icon = TrayIcon::new()?;

        // SAFETY: a null name asks for the executable's own module, which lives as long as
        // the process.
        let instance =
            unsafe { GetModuleHandleW(PCWSTR::null()) }.map_err(os("GetModuleHandleW"))?;

        let class = WNDCLASSEXW {
            cbSize: struct_size::<WNDCLASSEXW>(),
            lpfnWndProc: Some(window_procedure),
            hInstance: instance.into(),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };

        // SAFETY: `class` is fully initialised and its strings are static.
        if unsafe { RegisterClassExW(&raw const class) } == 0 {
            return Err(Error::last_os("RegisterClassExW"));
        }

        // SAFETY: the name is a static NUL-terminated string the call only reads.
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let taskbar_created = NonZeroU32::new(taskbar_created);

        let inbox = NonNull::from(Box::leak(Box::new(Inbox {
            events: RefCell::new(VecDeque::with_capacity(8)),
            taskbar_created,
            destroyed: Cell::new(false),
        })));

        let title = HSTRING::from(DISPLAY_NAME);

        // LAYERED + TRANSPARENT: per-pixel alpha, and clicks fall through to the desktop.
        // TOOLWINDOW + NOACTIVATE: not in Alt+Tab, never takes focus.
        // SAFETY: the class is registered, and the window copies the title, which outlives
        // the call. The creation parameter is the leaked inbox, which outlives the window
        // because `Window::drop` frees it only after the window is destroyed, and which is
        // freed below if creation fails.
        let created = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS_NAME,
                &title,
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                instance,
                Some(inbox.as_ptr().cast_const().cast()),
            )
        };

        let hwnd = match created {
            Ok(hwnd) => hwnd,
            Err(error) => {
                // SAFETY: the pointer came from `Box::leak` above and nothing else owns it. A
                // window that got as far as WM_NCCREATE was destroyed before CreateWindowExW
                // returned, and its WM_NCDESTROY cleared the user data, so no window
                // procedure can reach the inbox any more.
                drop(unsafe { Box::from_raw(inbox.as_ptr()) });

                return Err(os("CreateWindowExW")(error));
            }
        };

        Ok(Self {
            hwnd,
            inbox,
            tray_icon,
        })
    }

    /// The state shared with the window procedure.
    fn inbox(&self) -> &Inbox {
        // SAFETY: `self.inbox` came from `Box::leak` in `create` and is freed only in `Drop`,
        // so it is alive while `self` is borrowed. Neither this type nor the window procedure
        // ever creates a `&mut` to it, so shared references may coexist.
        unsafe { self.inbox.as_ref() }
    }

    /// The window handle, as long as the window exists. The system can destroy the window
    /// behind our back (on `WM_CLOSE`, for example); after that the handle may be reused
    /// by another window, so it must not be passed to any call.
    fn live(&self) -> Result<HWND, Error> {
        if self.inbox().destroyed.get() {
            return Err(Error::WindowGone);
        }

        Ok(self.hwnd)
    }

    /// Waits for the next event, running the message loop as needed. `None` once the
    /// window has been destroyed and the quit message arrived.
    #[must_use]
    pub fn next_event(&self) -> Option<Event> {
        loop {
            if let Some(event) = self.inbox().pop() {
                return Some(event);
            }

            let mut message = MSG::default();

            // SAFETY: `message` is a valid out pointer; a null window reads every message
            // posted to this thread.
            let status = unsafe { GetMessageW(&raw mut message, HWND::default(), 0, 0) };

            // 0 is WM_QUIT. -1 reports invalid arguments, which these are not, so it ends
            // the loop as well rather than spinning.
            if status.0 <= 0 {
                return None;
            }

            // SAFETY: `message` is a local GetMessageW just filled in; TranslateMessage only
            // reads it.
            let _made_character_message = unsafe { TranslateMessage(&raw const message) };

            // SAFETY: `message` is the same filled-in local, only read. The window procedure's
            // result is for the system, not us.
            unsafe { DispatchMessageW(&raw const message) };
        }
    }

    /// Pixels per DIP on the monitor the window is on.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn scale(&self) -> Result<f32, Error> {
        let hwnd = self.live()?;

        // SAFETY: takes the handle by value and reads no memory; `live` checked the window
        // still exists.
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) };

        Ok(dpi::scale_for_dpi(dpi))
    }

    /// Starts or restarts a timer that fires every `period`.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn set_timer(&self, timer: Timer, period: Duration) -> Result<(), Error> {
        let hwnd = self.live()?;
        let millis = u32::try_from(period.max(MIN_TIMER).as_millis()).unwrap_or(u32::MAX);

        // SAFETY: `hwnd` is a live window of this thread and no callback is passed, so the
        // timer arrives as WM_TIMER through the window procedure.
        let id = unsafe { SetTimer(hwnd, timer.id(), millis, None) };

        if id == 0 {
            return Err(Error::last_os("SetTimer"));
        }

        Ok(())
    }

    /// Moves and sizes the window, at the bottom of the z-order.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn place(&self, (x, y): (i32, i32), (width, height): (i32, i32)) -> Result<(), Error> {
        let hwnd = self.live()?;

        // SAFETY: `hwnd` is a live window of this thread; the call takes plain values only.
        unsafe { SetWindowPos(hwnd, HWND_BOTTOM, x, y, width, height, SWP_NOACTIVATE) }
            .map_err(os("SetWindowPos"))
    }

    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn show(&self) -> Result<(), Error> {
        let hwnd = self.live()?;

        // SAFETY: `hwnd` is a live window of this thread; the call takes plain values only.
        let _was_visible = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };

        Ok(())
    }

    /// Puts the surface's pixels on screen with the window's top-left at `position`.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn present(&self, surface: &Surface, (x, y): (i32, i32)) -> Result<(), Error> {
        let hwnd = self.live()?;

        let oversized = |source| Error::Oversized {
            call: "UpdateLayeredWindow",
            source,
        };

        let size = SIZE {
            cx: i32::try_from(surface.width()).map_err(oversized)?,
            cy: i32::try_from(surface.height()).map_err(oversized)?,
        };

        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER_BYTE,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA_BYTE,
        };

        // SAFETY: `hwnd` is a live layered window of this thread; every pointer refers to a
        // local that outlives the call and is only read; the DC holds a 32-bit premultiplied
        // DIB of `size` that `surface` keeps alive for the call.
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                HDC::default(),
                Some(&POINT { x, y }),
                Some(&raw const size),
                surface.dc(),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&raw const blend),
                ULW_ALPHA,
            )
        }
        .map_err(os("UpdateLayeredWindow"))
    }

    /// Adds the tray icon, also again after Explorer restarts. Tooltip text beyond what
    /// Windows shows is cut, here and in the methods below.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn add_tray_icon(&mut self, pose: Pose, tooltip: &str) -> Result<(), Error> {
        self.tray_icon.add(self.live()?, pose, tooltip)
    }

    /// Makes the tray icon show `pose` and `tooltip`, with one shell call at most. Unlike the
    /// setters below it tries again after a failure, and the call can block while Explorer
    /// hangs, so this belongs on samples and not on animation frames.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn update_tray_icon(&mut self, pose: Pose, tooltip: &str) -> Result<(), Error> {
        self.tray_icon.update(self.live()?, pose, tooltip)
    }

    /// Changes the tray icon's image. Until the icon is added, and after a failure until
    /// `update_tray_icon` succeeds, this does nothing and returns `Ok`.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn set_tray_pose(&mut self, pose: Pose) -> Result<(), Error> {
        self.tray_icon.set_pose(self.live()?, pose)
    }

    /// Changes the tray icon's tooltip, under the same conditions as `set_tray_pose`.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn set_tray_tooltip(&mut self, tooltip: &str) -> Result<(), Error> {
        self.tray_icon.set_tooltip(self.live()?, tooltip)
    }

    /// Shows the tray menu and returns once it closes; see `tray::show_menu`.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the Win32 call that failed.
    pub fn show_tray_menu(
        &self,
        problem: Option<&str>,
        settings: &Config,
        starts_with_windows: bool,
    ) -> Result<(), Error> {
        tray::show_menu(self.live()?, problem, settings, starts_with_windows)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Ok(hwnd) = self.live() {
            // SAFETY: `hwnd` is a live window of this thread. Destroying it runs the window
            // procedure, which removes the tray icon and touches only the inbox, still
            // allocated at this point.
            let destroyed = unsafe { DestroyWindow(hwnd) };

            // Only an invalid handle makes this fail, which `live` rules out.
            debug_assert!(destroyed.is_ok(), "DestroyWindow failed");
        }

        // A window that still exists could still reach the inbox, so it is leaked rather
        // than freed. Only a failed DestroyWindow gets here.
        if !self.inbox().destroyed.get() {
            return;
        }

        // SAFETY: the pointer came from `Box::leak` in `create` and is freed exactly once,
        // here. The window is destroyed, and WM_NCDESTROY, which DestroyWindow sends right
        // after WM_DESTROY, cleared the user data, so the window procedure can no longer
        // reach it; `&mut self` rules out any reference from `Window::inbox` still alive.
        drop(unsafe { Box::from_raw(self.inbox.as_ptr()) });
    }
}

/// The primary monitor's work area (the screen minus the taskbar), in physical pixels.
///
/// # Errors
///
/// Returns the [`Error`] of the Win32 call that failed.
pub fn work_area() -> Result<ScreenRect, Error> {
    let mut rect = RECT::default();

    // SAFETY: SPI_GETWORKAREA writes one RECT through the pointer, which points at `rect`.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(ptr::from_mut(&mut rect).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .map_err(os("SystemParametersInfoW"))?;

    Ok(ScreenRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

extern "system" fn window_procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCCREATE => attach_inbox(hwnd, lparam),
        WM_WINDOWPOSCHANGING => {
            keep_at_bottom(lparam);
            return LRESULT(0);
        }
        _ => {}
    }

    // SAFETY: `hwnd` is the window this procedure was called for, so it is alive for the
    // call; reading its user data touches no memory of ours.
    let address = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };

    // SAFETY: the user data is null (before WM_NCCREATE, after WM_NCDESTROY) or the inbox
    // the owning `Window` frees only after the window is destroyed. Only shared references
    // to it are ever created.
    let Some(inbox) = (unsafe { (address as *const Inbox).as_ref() }) else {
        return default_procedure(hwnd, message, wparam, lparam);
    };

    if let Some(event) = translate(message, wparam, lparam, inbox.taskbar_created) {
        inbox.push(event);
        return LRESULT(0);
    }

    match message {
        WM_DESTROY => {
            inbox.destroyed.set(true);

            // Here rather than in `Window::drop`, so the icon also goes when the system
            // destroys the window (an outside WM_CLOSE, for one). Fails when the icon was
            // never added or Explorer is not running; either way no icon is left behind.
            #[expect(
                clippy::let_underscore_must_use,
                reason = "failure leaves nothing to clean up"
            )]
            let _ = tray::remove(hwnd);

            // SAFETY: takes a plain exit code and posts WM_QUIT to this thread's queue, which
            // ends `Window::next_event` once the queue drains.
            unsafe { PostQuitMessage(0) };

            LRESULT(0)
        }
        WM_NCDESTROY => {
            // SAFETY: `hwnd` is still alive during WM_NCDESTROY; storing 0 detaches the inbox
            // so no later message can reach it after its owner frees it.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };

            default_procedure(hwnd, message, wparam, lparam)
        }
        _ => default_procedure(hwnd, message, wparam, lparam),
    }
}

fn default_procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: forwards the arguments the system passed to the window procedure unchanged.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Stores the inbox passed to `CreateWindowExW` in the window's user data.
fn attach_inbox(hwnd: HWND, lparam: LPARAM) {
    // SAFETY: for WM_NCCREATE, lParam points at the CREATESTRUCTW of this creation, valid for
    // the duration of the message.
    let Some(create) = (unsafe { (lparam.0 as *const CREATESTRUCTW).as_ref() }) else {
        return;
    };

    // SAFETY: `hwnd` is the window being created, alive for the call. The stored value is
    // the inbox address `Window::create` passed, which stays valid until WM_NCDESTROY
    // clears it, and is only ever read back as a shared reference.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize) };
}

/// Anything that tries to raise the window is sent back to the bottom of the z-order.
fn keep_at_bottom(lparam: LPARAM) {
    // SAFETY: for WM_WINDOWPOSCHANGING, lParam points at a WINDOWPOS the system owns and lets
    // the window procedure modify for the duration of the message.
    let Some(position) = (unsafe { (lparam.0 as *mut WINDOWPOS).as_mut() }) else {
        return;
    };

    position.hwndInsertAfter = HWND_BOTTOM;
    position.flags &= !SWP_NOZORDER;
}

/// The event a message stands for, if the application cares about it.
fn translate(
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    taskbar_created: Option<NonZeroU32>,
) -> Option<Event> {
    match message {
        WM_TIMER => Timer::from_id(wparam.0).map(Event::Timer),
        WM_TRAY => {
            let mouse = u32::try_from(lparam.0).ok()?;

            (mouse == WM_RBUTTONUP || mouse == WM_CONTEXTMENU).then_some(Event::TrayMenu)
        }
        WM_COMMAND => {
            let id = u16::try_from(wparam.0 & 0xFFFF).ok()?;

            MenuCommand::from_id(id).map(Event::Menu)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => Some(Event::DisplayChanged),
        _ if taskbar_created.map(NonZeroU32::get) == Some(message) => Some(Event::TaskbarCreated),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;

    use super::*;

    const TASKBAR_CREATED: u32 = 0xC123;

    fn event(message: u32, wparam: usize, lparam: isize) -> Option<Event> {
        translate(
            message,
            WPARAM(wparam),
            LPARAM(lparam),
            NonZeroU32::new(TASKBAR_CREATED),
        )
    }

    #[test]
    fn timers_map_by_id_and_foreign_ids_are_ignored() {
        assert_eq!(event(WM_TIMER, 1, 0), Some(Event::Timer(Timer::Sample)));
        assert_eq!(event(WM_TIMER, 2, 0), Some(Event::Timer(Timer::Frame)));
        assert_eq!(event(WM_TIMER, 77, 0), None);
    }

    #[test]
    fn exit_command_ignores_the_notification_code_in_the_high_word() {
        assert_eq!(
            event(WM_COMMAND, 0x0001_0002, 0),
            Some(Event::Menu(MenuCommand::Exit))
        );

        assert_eq!(
            event(WM_COMMAND, 3, 0),
            Some(Event::Menu(MenuCommand::Autostart))
        );

        assert_eq!(event(WM_COMMAND, 9, 0), None);
    }

    #[test]
    fn the_retired_reload_id_means_nothing() {
        assert_eq!(event(WM_COMMAND, 1, 0), None);
    }

    #[test]
    fn settings_ids_are_grouped_by_submenu_in_menu_order() {
        use poplar_core::config::Anchor;
        use poplar_core::settings::{Pace, Palette};

        let expected = [
            (100, Choice::Position(Anchor::TopLeft)),
            (103, Choice::Position(Anchor::BottomRight)),
            (120, Choice::Interval(Pace::OneSecond)),
            (122, Choice::Interval(Pace::FiveSeconds)),
            (140, Choice::Color(Palette::White)),
            (141, Choice::Color(Palette::Black)),
        ];

        for (id, choice) in expected {
            assert_eq!(
                event(WM_COMMAND, id, 0),
                Some(Event::Menu(MenuCommand::Setting(choice)))
            );
        }
    }

    #[test]
    fn every_menu_command_has_its_own_id_that_maps_back_to_it() {
        let settings = Group::ALL
            .into_iter()
            .flat_map(|group| group.choices().iter().copied().map(MenuCommand::Setting));

        let commands: Vec<MenuCommand> = [MenuCommand::Autostart, MenuCommand::Exit]
            .into_iter()
            .chain(settings)
            .collect();

        for command in &commands {
            assert_eq!(MenuCommand::from_id(command.id()), Some(*command));
        }

        for group in Group::ALL {
            assert!(u16::try_from(group.choices().len()).is_ok_and(|len| len <= SETTING_GROUP_SPAN));
        }
    }

    #[test]
    fn only_a_right_click_on_the_tray_icon_opens_the_menu() {
        let right_click = isize::try_from(WM_RBUTTONUP).unwrap_or_default();

        assert_eq!(event(WM_TRAY, 0, right_click), Some(Event::TrayMenu));

        let mouse_move = isize::try_from(WM_MOUSEMOVE).unwrap_or_default();

        assert_eq!(event(WM_TRAY, 0, mouse_move), None);
    }

    #[test]
    fn taskbar_created_is_recognised_by_its_registered_id() {
        assert_eq!(event(TASKBAR_CREATED, 0, 0), Some(Event::TaskbarCreated));
    }

    #[test]
    fn inbox_drops_duplicate_pending_events() {
        let inbox = Inbox {
            events: RefCell::new(VecDeque::new()),
            taskbar_created: NonZeroU32::new(TASKBAR_CREATED),
            destroyed: Cell::new(false),
        };

        inbox.push(Event::Timer(Timer::Frame));
        inbox.push(Event::Timer(Timer::Frame));
        inbox.push(Event::Timer(Timer::Sample));

        assert_eq!(inbox.pop(), Some(Event::Timer(Timer::Frame)));
        assert_eq!(inbox.pop(), Some(Event::Timer(Timer::Sample)));
        assert_eq!(inbox.pop(), None);
    }
}
