use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::ptr;
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SetTimer, SetWindowPos, ShowWindow,
    SystemParametersInfoW, TranslateMessage, UpdateLayeredWindow, HWND_BOTTOM, MSG,
    SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNOACTIVATE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, WINDOWPOS, WM_APP, WM_COMMAND, WM_CONTEXTMENU,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER,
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

pub(super) const WM_TRAY: u32 = WM_APP + 1;

const MIN_TIMER: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Timer(Timer),
    TrayMenu,
    Menu(MenuCommand),
    DisplayChanged,
    TaskbarCreated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timer {
    Sample,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    Autostart,
    Exit,
    Setting(Choice),
}

const SETTING_IDS_FROM: u16 = 100;
const SETTING_GROUP_SPAN: u16 = 20;

impl MenuCommand {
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

    let place = group
        .choices()
        .iter()
        .position(|item| *item == choice)
        .and_then(|place| u16::try_from(place).ok())
        .unwrap_or_default();

    SETTING_IDS_FROM + group_index * SETTING_GROUP_SPAN + place
}

thread_local! {
    static INBOX: Inbox = const { Inbox::new() };
}

struct Inbox {
    events: RefCell<VecDeque<Event>>,
    taskbar_created: Cell<Option<NonZeroU32>>,
    destroyed: Cell<bool>,
}

impl Inbox {
    const fn new() -> Self {
        Self {
            events: RefCell::new(VecDeque::new()),
            taskbar_created: Cell::new(None),
            destroyed: Cell::new(false),
        }
    }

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

const AC_SRC_OVER_BYTE: u8 = low_byte(AC_SRC_OVER);
const AC_SRC_ALPHA_BYTE: u8 = low_byte(AC_SRC_ALPHA);

const fn low_byte(value: u32) -> u8 {
    value.to_le_bytes()[0]
}

#[derive(Debug)]
pub struct Window {
    hwnd: HWND,
    tray_icon: TrayIcon,
}

impl Window {
    pub fn create() -> Result<Self, Error> {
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

        INBOX.with(|inbox| {
            inbox.taskbar_created.set(NonZeroU32::new(taskbar_created));
        });

        let title = HSTRING::from(DISPLAY_NAME);

        // SAFETY: the class is registered, and the window copies the title, which outlives
        // the call.
        let hwnd = unsafe {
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
                None,
            )
        }
        .map_err(os("CreateWindowExW"))?;

        Ok(Self { hwnd, tray_icon })
    }

    fn live(&self) -> Result<HWND, Error> {
        if INBOX.with(|inbox| inbox.destroyed.get()) {
            return Err(Error::WindowGone);
        }

        Ok(self.hwnd)
    }

    #[must_use]
    pub fn next_event(&self) -> Option<Event> {
        loop {
            if let Some(event) = INBOX.with(Inbox::pop) {
                return Some(event);
            }

            let mut message = MSG::default();

            // SAFETY: `message` is a valid out pointer; a null window reads every message
            // posted to this thread.
            let status = unsafe { GetMessageW(&raw mut message, HWND::default(), 0, 0) };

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

    pub fn scale(&self) -> Result<f32, Error> {
        let hwnd = self.live()?;

        // SAFETY: takes the handle by value and reads no memory; `live` checked the window
        // still exists.
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) };

        Ok(dpi::scale_for_dpi(dpi))
    }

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

    pub fn place(&self, (x, y): (i32, i32), (width, height): (i32, i32)) -> Result<(), Error> {
        let hwnd = self.live()?;

        // SAFETY: `hwnd` is a live window of this thread; the call takes plain values only.
        unsafe { SetWindowPos(hwnd, HWND_BOTTOM, x, y, width, height, SWP_NOACTIVATE) }
            .map_err(os("SetWindowPos"))
    }

    pub fn show(&self) -> Result<(), Error> {
        let hwnd = self.live()?;

        // SAFETY: `hwnd` is a live window of this thread; the call takes plain values only.
        let _was_visible = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };

        Ok(())
    }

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

    pub fn add_tray_icon(&mut self, pose: Pose, tooltip: &str) -> Result<(), Error> {
        self.tray_icon.add(self.live()?, pose, tooltip)
    }

    pub fn update_tray_icon(&mut self, pose: Pose, tooltip: &str) -> Result<(), Error> {
        self.tray_icon.update(self.live()?, pose, tooltip)
    }

    pub fn set_tray_pose(&mut self, pose: Pose) -> Result<(), Error> {
        self.tray_icon.set_pose(self.live()?, pose)
    }

    pub fn set_tray_tooltip(&mut self, tooltip: &str) -> Result<(), Error> {
        self.tray_icon.set_tooltip(self.live()?, tooltip)
    }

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
            // SAFETY: `hwnd` is a live window of this thread; the call takes plain values only.
            let destroyed = unsafe { DestroyWindow(hwnd) };

            debug_assert!(destroyed.is_ok(), "DestroyWindow failed");
        }
    }
}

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
    if message == WM_WINDOWPOSCHANGING {
        keep_at_bottom(lparam);

        return LRESULT(0);
    }

    let taskbar_created = INBOX.with(|inbox| inbox.taskbar_created.get());

    if let Some(event) = translate(message, wparam, lparam, taskbar_created) {
        INBOX.with(|inbox| inbox.push(event));

        return LRESULT(0);
    }

    if message == WM_DESTROY {
        INBOX.with(|inbox| inbox.destroyed.set(true));

        #[expect(
            clippy::let_underscore_must_use,
            reason = "failure leaves nothing to clean up"
        )]
        let _ = tray::remove(hwnd);

        // SAFETY: takes a plain exit code and posts WM_QUIT to this thread's queue, which
        // ends `Window::next_event` once the queue drains.
        unsafe { PostQuitMessage(0) };

        return LRESULT(0);
    }

    // SAFETY: forwards the arguments the system passed to the window procedure unchanged.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn keep_at_bottom(lparam: LPARAM) {
    // SAFETY: for WM_WINDOWPOSCHANGING, lParam points at a WINDOWPOS the system owns and lets
    // the window procedure modify for the duration of the message.
    let Some(position) = (unsafe { (lparam.0 as *mut WINDOWPOS).as_mut() }) else {
        return;
    };

    position.hwndInsertAfter = HWND_BOTTOM;
    position.flags &= !SWP_NOZORDER;
}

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
        let inbox = Inbox::new();

        inbox.push(Event::Timer(Timer::Frame));
        inbox.push(Event::Timer(Timer::Frame));
        inbox.push(Event::Timer(Timer::Sample));

        assert_eq!(inbox.pop(), Some(Event::Timer(Timer::Frame)));
        assert_eq!(inbox.pop(), Some(Event::Timer(Timer::Sample)));
        assert_eq!(inbox.pop(), None);
    }
}
