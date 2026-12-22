//! Hiding ZHU: out of the taskbar, out of Alt+Tab and out of screen captures, and back again.
//!
//! Windows decides the first two from one bit of a window's extended style: a "tool window" has no
//! taskbar button and is left out of Alt+Tab and Task View. While the switch is on, every ZHU
//! window (main, floating icon) carries that bit. The windows stay on screen where they
//! were and ZHU stays in Task Manager. Its tray icon goes too (lib.rs, `apply_hidden_from_bars`):
//! a minimized ZHU comes back through the floating icon, or by starting ZHU again.
//!
//! The same switch leaves those windows out of screen captures (screenshots, recordings, screen
//! sharing): Windows draws them on the display as before and omits them from what a capture
//! receives. That is the documented display affinity "exclude from capture" (Windows 10 2004 and
//! later; older versions show a black rectangle in the capture instead). It covers what Windows
//! composes, so not a camera pointed at the screen, and not a window of another program.
//!
//! While ZHU is hidden this way its main window also stays on top of other windows: with no taskbar
//! button and no Alt+Tab entry, a window that went behind others could only be found through the
//! tray. If anything takes that away while ZHU is hidden, the hook below puts it back at once.
//!
//! Being on top has a side effect that is undone here: when the window the user works in closes
//! or is minimized, Windows hands the keyboard to the next window from the top, which is ZHU. The
//! user did not ask for that, so ZHU passes the keyboard on to the window under it, where it
//! would have gone without ZHU. A click on ZHU, or ZHU coming forward because it was asked to,
//! keeps the keyboard as before.
//!
//! Three things make the taskbar part more than setting the bit once:
//!   * The taskbar is only certain to notice the change on a window that is hidden at that moment,
//!     so a visible window is hidden, changed and shown again (the order Windows documents).
//!   * The window library writes the whole extended style again on most state changes (show, hide,
//!     maximize, always on top), without the bit. A hook on the style change puts
//!     the bit back before the new style takes effect.
//!   * Windows does not move a minimized tool window off screen: it leaves a small title-bar stub
//!     at the bottom-left of the desktop. The same hook sends it to where minimized windows go.
//!
//! ZHU opens the way it closed: hidden again if it was (start_state.rs, `hide_at_start`).

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager, WebviewWindow};

static HIDDEN: AtomicBool = AtomicBool::new(false);
/// ZHU is taking a screenshot itself and wants its windows left out of it (see `set_shield`).
static SHIELD: AtomicBool = AtomicBool::new(false);

/// Every window ZHU has. The chat tabs are not windows of their own: they sit inside the main one.
const LABELS: [&str; 2] = ["main", crate::bubble::LABEL];

const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_APPWINDOW: u32 = 0x0004_0000;

/// A window's extended style with ZHU hidden or shown; every other bit is kept. The window
/// library gives both windows the "app window" bit, so that is what "shown" restores (the
/// floating icon stays off the taskbar through `skipTaskbar`, which is separate).
fn ex_style(current: u32, hidden: bool) -> u32 {
    if hidden {
        (current | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW
    } else {
        (current | WS_EX_APPWINDOW) & !WS_EX_TOOLWINDOW
    }
}

pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

/// ZHU's windows are left out of screen captures: while it is hidden, and for the moment of a
/// screenshot ZHU takes itself.
fn out_of_captures() -> bool {
    HIDDEN.load(Ordering::SeqCst) || SHIELD.load(Ordering::SeqCst)
}

/// Tell Windows, for every window ZHU has, whether captures may include it.
fn protect(app: &AppHandle) {
    let excluded = out_of_captures();
    for w in windows(app) {
        let _ = w.set_content_protected(excluded);
    }
}

/// ZHU's windows that are open now. Looked up as windows, not "webview windows": with a chat tab
/// open, the main window also holds that website's page, and Tauri then no longer counts it as a
/// webview window (see `crate::main_window`).
fn windows(app: &AppHandle) -> impl Iterator<Item = tauri::Window> + '_ {
    LABELS.into_iter().filter_map(|label| app.get_window(label))
}

/// Leave ZHU's windows out of a screenshot ZHU is about to take, and end that again. While ZHU is
/// hidden they are left out anyway, and ending the shield does not bring them back.
pub fn set_shield(app: &AppHandle, on: bool) {
    SHIELD.store(on, Ordering::SeqCst);
    protect(app);
}

/// Prepare a window for the switch. Call once per window, on the main thread. A window made while
/// ZHU is hidden (the floating icon is made on first use) is hidden from the start.
pub fn install(window: &WebviewWindow) {
    imp::install(window);
    if out_of_captures() {
        let _ = window.set_content_protected(true);
    }
    if is_hidden() {
        imp::apply(&window.as_ref().window(), true);
    }
}

/// Hide ZHU from the taskbar, Alt+Tab and screen captures, or show it there again.
pub fn set_hidden(app: &AppHandle, hidden: bool) {
    // The switch first, then the windows: the style hook reads it while they change.
    HIDDEN.store(hidden, Ordering::SeqCst);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || apply_all(&handle, hidden));
}

/// ZHU closed hidden: hidden again before its main window is first shown, so it never appears in
/// the taskbar or a capture while it starts. On the main thread, at once (`set_hidden` follows to
/// do the rest).
pub fn hide_at_start(app: &AppHandle) {
    HIDDEN.store(true, Ordering::SeqCst);
    apply_all(app, true);
}

/// Every ZHU window as the switch says. On the main thread.
fn apply_all(app: &AppHandle, hidden: bool) {
    protect(app);
    for w in windows(app) {
        imp::apply(&w, hidden);
    }
    // The main window is on top of other windows exactly while ZHU is hidden.
    if let Some(main) = crate::main_window(app) {
        let _ = main.set_always_on_top(hidden);
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::Once;

    use tauri::WebviewWindow;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_TRANSITIONS_FORCEDISABLED};
    use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GW_HWNDNEXT, HWND_TOPMOST, STYLESTRUCT, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOW, SW_SHOWNA, WINDOWPOS, WINEVENT_OUTOFCONTEXT, WM_ACTIVATE, WM_APP, WM_NCDESTROY, WM_STYLECHANGING, WM_WINDOWPOSCHANGED,
        WM_WINDOWPOSCHANGING, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };

    use super::{ex_style, HIDDEN};

    /// Any number that no other subclass of these windows uses ("ZHU" + 2; resize_cursor.rs has + 1).
    const SUBCLASS_ID: usize = 0x5A48_5502;
    /// Where Windows itself puts a minimized window that has a taskbar button.
    const PARKED: i32 = -32000;

    /// Which window a hook is on (the hook's reference data).
    const OTHER: usize = 0;
    const MAIN: usize = 1;

    /// The window of another program that was last in front (0: none seen yet).
    static LAST_OTHER: AtomicIsize = AtomicIsize::new(0);
    /// Sent to itself by a ZHU window that got the keyboard without a click: once Windows is done
    /// handing it over, see whether it should go on to the window under ZHU (`pass_on`).
    const WM_PASS_ON: u32 = WM_APP + 0x5A2;

    pub fn install(window: &WebviewWindow) {
        let Ok(hwnd) = window.hwnd() else { return };
        let role = if window.label() == "main" { MAIN } else { OTHER };
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, role);
        }
        // Which window of another program is in front is noted as it changes (on this thread,
        // which is the one that makes the windows and runs their messages).
        static WATCH: Once = Once::new();
        WATCH.call_once(|| unsafe {
            let _ = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(came_in_front), 0, 0, WINEVENT_OUTOFCONTEXT);
        });
    }

    /// Windows says which window came in front. It must never panic: it is called by Windows.
    unsafe extern "system" fn came_in_front(_hook: HWINEVENTHOOK, _event: u32, hwnd: HWND, _object: i32, _child: i32, _thread: u32, _time: u32) {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != 0 && pid != std::process::id() {
            LAST_OTHER.store(hwnd.0 as isize, Ordering::SeqCst);
        }
    }

    /// A window the keyboard can go to: one the user sees and can work in.
    unsafe fn takes_keyboard(hwnd: HWND) -> bool {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), std::mem::size_of::<u32>() as u32);
            let mut rect = RECT::default();
            let sized = GetWindowRect(hwnd, &mut rect).is_ok() && rect.right > rect.left && rect.bottom > rect.top;
            pid != std::process::id()
                && IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && IsWindowEnabled(hwnd).as_bool()
                && style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
                && cloaked == 0
                && sized
        }
    }

    /// A window of a hidden ZHU has the keyboard, and not by a click. If the window that had it
    /// is gone (closed, hidden or minimized), Windows only gave it to ZHU because ZHU is on top:
    /// it goes on to the window under ZHU. Otherwise ZHU was brought forward on purpose.
    unsafe fn pass_on(hwnd: HWND) {
        unsafe {
            let last = HWND(LAST_OTHER.load(Ordering::SeqCst) as *mut c_void);
            if last.0.is_null() || GetForegroundWindow() != hwnd {
                return;
            }
            let there = IsWindow(Some(last)).as_bool() && IsWindowVisible(last).as_bool() && !IsIconic(last).as_bool();
            if there {
                return;
            }
            let mut next = GetWindow(hwnd, GW_HWNDNEXT);
            // (Never endlessly: a broken chain of windows ends the search.)
            for _ in 0..2000 {
                let Ok(window) = next else { return };
                if takes_keyboard(window) {
                    let _ = SetForegroundWindow(window);
                    return;
                }
                next = GetWindow(window, GW_HWNDNEXT);
            }
        }
    }

    unsafe fn is_topmost(hwnd: HWND) -> bool {
        unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
    }

    pub fn apply(window: &tauri::Window, hidden: bool) {
        let Ok(hwnd) = window.hwnd() else { return };
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let wanted = ex_style(current, hidden);
            if wanted == current {
                return;
            }
            if !IsWindowVisible(hwnd).as_bool() {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted as isize);
                return;
            }
            // Hide, change, show. Hiding the window the user is working in hands the focus to
            // another one, so that window takes it back; any other is shown without taking it.
            let had_focus = GetForegroundWindow() == hwnd;
            transitions(hwnd, false); // no fade out and in: the window just stays where it is
            let _ = ShowWindow(hwnd, SW_HIDE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted as isize);
            let _ = ShowWindow(hwnd, if had_focus { SW_SHOW } else { SW_SHOWNA });
            if had_focus {
                let _ = SetForegroundWindow(hwnd);
            }
            transitions(hwnd, true);
        }
    }

    /// The show and hide animations of one window, on or off.
    unsafe fn transitions(hwnd: HWND, enabled: bool) {
        let disabled: BOOL = (!enabled).into();
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, (&disabled as *const BOOL).cast(), std::mem::size_of::<BOOL>() as u32);
        }
    }

    /// The window procedure hook. It must never panic: it is called by Windows.
    unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, role: usize) -> LRESULT {
        if HIDDEN.load(Ordering::SeqCst) {
            if msg == WM_STYLECHANGING && wparam.0 as i32 == GWL_EXSTYLE.0 {
                // The extended style is about to be replaced: the new one keeps ZHU hidden.
                let style = lparam.0 as *mut STYLESTRUCT;
                if !style.is_null() {
                    unsafe {
                        (*style).styleNew = ex_style((*style).styleNew, true);
                    }
                }
            } else if msg == WM_WINDOWPOSCHANGING && lparam.0 != 0 {
                unsafe { placing(hwnd, &mut *(lparam.0 as *mut WINDOWPOS)) };
            } else if msg == WM_WINDOWPOSCHANGED && role == MAIN {
                // The main window was moved or shown, or got a new place among the windows.
                unsafe { keep_on_top(hwnd) };
            } else if msg == WM_ACTIVATE && wparam.0 & 0xFFFF == 1 && lparam.0 == 0 {
                // It got the keyboard without a click, and not from another ZHU window: looked
                // at once Windows is done handing it over.
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_PASS_ON, WPARAM(0), LPARAM(0));
                }
            } else if msg == WM_PASS_ON {
                unsafe { pass_on(hwnd) };
                return LRESULT(0);
            }
        }
        if msg == WM_NCDESTROY {
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID);
            }
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    /// The main window of a hidden ZHU is on screen but no longer "always on top" (another program
    /// or a tool took that away, or it has just been shown): it is made so again. Placing it
    /// sends this window the same message again, so the flag keeps that from repeating.
    unsafe fn keep_on_top(hwnd: HWND) {
        static BUSY: AtomicBool = AtomicBool::new(false);
        unsafe {
            if is_topmost(hwnd) || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return;
            }
            if BUSY.swap(true, Ordering::SeqCst) {
                return;
            }
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            BUSY.store(false, Ordering::SeqCst);
        }
    }

    /// A window of a hidden ZHU is about to be moved or shown; `position` is what Windows is about
    /// to do and may be changed here.
    unsafe fn placing(hwnd: HWND, position: &mut WINDOWPOS) {
        // Placed as a minimized window: off screen, not as a stub on the desktop.
        if unsafe { IsIconic(hwnd) }.as_bool() && position.flags.0 & SWP_NOMOVE.0 == 0 {
            position.x = PARKED;
            position.y = PARKED;
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use tauri::WebviewWindow;

    pub fn install(_window: &WebviewWindow) {}

    /// Elsewhere only the main window has a taskbar or dock entry to leave out.
    pub fn apply(window: &tauri::Window, hidden: bool) {
        if window.label() == "main" {
            let _ = window.set_skip_taskbar(hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the window library writes for a plain window: window edge + app window.
    const PLAIN: u32 = 0x0004_0100;
    /// A window kept on top and see-through (the opacity control): topmost, layered.
    const ON_TOP_SEE_THROUGH: u32 = PLAIN | 0x0000_0008 | 0x0008_0000;

    #[test]
    fn hiding_swaps_the_two_bits_and_keeps_the_rest() {
        for style in [PLAIN, ON_TOP_SEE_THROUGH] {
            let hidden = ex_style(style, true);
            assert_ne!(hidden & WS_EX_TOOLWINDOW, 0);
            assert_eq!(hidden & WS_EX_APPWINDOW, 0);
            assert_eq!(hidden & !(WS_EX_TOOLWINDOW | WS_EX_APPWINDOW), style & !WS_EX_APPWINDOW);
        }
    }

    #[test]
    fn showing_again_gives_back_the_style_it_had() {
        for style in [PLAIN, ON_TOP_SEE_THROUGH] {
            assert_eq!(ex_style(ex_style(style, true), false), style);
        }
    }

    #[test]
    fn a_style_the_window_library_writes_while_hidden_stays_hidden() {
        // This is what the hook does with each new style: the result is the same however often.
        let once = ex_style(PLAIN, true);
        assert_eq!(ex_style(once, true), once);
        assert_eq!(ex_style(ON_TOP_SEE_THROUGH, true), once | (ON_TOP_SEE_THROUGH & !PLAIN));
    }
}
