//! The Windows side of typing copied code: the keyboard hook, typing keys, the window in front and
//! its program, and the clipboard's sequence number.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{mpsc, Mutex, OnceLock};
    use std::time::Duration;

    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::DataExchange::{GetClipboardOwner, GetClipboardSequenceNumber};
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, GetKeyboardLayout, MapVirtualKeyExW, MapVirtualKeyW, SendInput, ToUnicodeEx, VkKeyScanExW, HKL, INPUT,
        INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_CHAR,
        MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CAPITAL, VK_DELETE, VK_LEFT, VK_RIGHT, VK_UP, VK_SHIFT, VK_BACK, VK_CONTROL, VK_END, VK_ESCAPE, VK_HOME, VK_LSHIFT, VK_LWIN,
        VK_MENU, VK_RETURN, VK_RSHIFT, VK_RWIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, SendMessageTimeoutW, GA_ROOTOWNER, GUITHREADINFO,
        SMTO_ABORTIFHUNG, WM_GETTEXT, WM_GETTEXTLENGTH, GetMessageW, GetWindowThreadProcessId, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
        UnhookWindowsHookEx, WindowFromPoint, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, WH_KEYBOARD_LL,
        WH_MOUSE_LL, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
        WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_USER,
    };

    use std::cell::RefCell;

    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, TreeScope_Descendants, UIA_AutomationIdPropertyId, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Line, UIA_TextPatternId,
    };

    use crate::typeahead::plan::{Key, Nav};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Variant::VARIANT;

    use crate::typeahead::place::{self, Page, Spot};
    use crate::typeahead::screen::{Caret, Shot, Word};
    use crate::typeahead::session::Read;
    use windows::core::Interface;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
        DIB_RGB_COLORS,
    };
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, OBJID_CARET};

    /// Marks the keys ZHU types (they are recognised as typed by a program in any case).
    const MARK: usize = 0x5A48_5501;

    /// `ZHU_TYPING_TEST=1`: keys typed by another program (a test script) count as the user's, and
    /// "Type the copied code" takes any text on the clipboard. Never set in normal use.
    pub fn test_mode() -> bool {
        static TEST: OnceLock<bool> = OnceLock::new();
        *TEST.get_or_init(|| std::env::var("ZHU_TYPING_TEST").is_ok_and(|v| v == "1"))
    }

    /// In test mode, `ZHU_TYPING_SIGHT=screen` leaves out every other way of seeing an editor than
    /// a picture of its window, and `ZHU_TYPING_CARET=pixels` also where Windows says the cursor
    /// is: so each way can be tried in the editors at hand.
    fn only(var: &str, value: &str) -> bool {
        test_mode() && std::env::var(var).is_ok_and(|v| v == value)
    }

    /// The window in front (for a popup or dialog, the program window that owns it), its process
    /// and its thread.
    pub fn foreground() -> (isize, u32, u32) {
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut pid = 0u32;
            let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let root = GetAncestor(hwnd, GA_ROOTOWNER);
            let root = if root.is_invalid() { hwnd } else { root };
            (root.0 as isize, pid, thread)
        }
    }

    /// The key makes a character in the keyboard layout of that thread's window.
    pub fn makes_char(vk: u32, thread: u32) -> bool {
        unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, Some(GetKeyboardLayout(thread))) != 0 }
    }

    pub fn clipboard_seq() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    /// The process that started another one.
    fn parent_of(pid: u32) -> Option<u32> {
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut parent = None;
            let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
            while more {
                if entry.th32ProcessID == pid {
                    parent = Some(entry.th32ParentProcessID);
                    break;
                }
                more = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
            parent
        }
    }

    /// What the clipboard holds was put there by ZHU itself or by the browser that shows the chat
    /// websites inside ZHU (WebView2's browser process, which ZHU starts): not by another program
    /// that happened to write the clipboard while ZHU was in front.
    pub fn clipboard_written_in_zhu() -> bool {
        unsafe {
            let Ok(owner) = GetClipboardOwner() else { return false };
            if owner.is_invalid() {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(owner, Some(&mut pid));
            let me = std::process::id();
            pid != 0 && (pid == me || parent_of(pid) == Some(me))
        }
    }

    fn is_down(vk: VIRTUAL_KEY) -> bool {
        unsafe { (GetAsyncKeyState(vk.0 as i32) as u16) & 0x8000 != 0 }
    }

    /// The Shift keys the user really holds, as the hook saw them (Windows' own state also counts
    /// the Shift presses ZHU types).
    static HELD_LSHIFT: AtomicBool = AtomicBool::new(false);
    static HELD_RSHIFT: AtomicBool = AtomicBool::new(false);
    /// Caps Lock is on (read when the hook starts, then followed by the hook).
    static CAPS_ON: AtomicBool = AtomicBool::new(false);

    /// The user holds a Shift key.
    pub fn shift_held() -> bool {
        HELD_LSHIFT.load(Ordering::SeqCst) || HELD_RSHIFT.load(Ordering::SeqCst)
    }

    thread_local! {
        /// UI Automation, made once on the thread that reads (the worker).
        static UIA: RefCell<Option<IUIAutomation>> = const { RefCell::new(None) };
        /// The line and column in the status bar of the window last looked at.
        static SPOT: RefCell<Option<(isize, IUIAutomationElement)>> = const { RefCell::new(None) };
        /// The window whose text for screen readers was seen not to be its page as it stands.
        static UNTRUE: RefCell<Option<isize>> = const { RefCell::new(None) };
    }

    fn automation() -> Option<IUIAutomation> {
        UIA.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    *slot = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
                }
            }
            slot.clone()
        })
    }

    /// Where the status bar of the window in front says the cursor is: VS Code and the editors
    /// made from it (Cursor, Windsurf, VSCodium) show it there, and show little else to other
    /// programs. The item is found once (by its fixed id, so in any language), then only read.
    /// The window in front is made from a browser, as VS Code and its relatives are: it may have
    /// such a status bar, and builds what it tells other programs only when first asked.
    pub fn may_have_spot() -> bool {
        let mut class = [0u16; 64];
        let n = unsafe { GetClassNameW(HWND(foreground().0 as *mut c_void), &mut class) }.max(0) as usize;
        String::from_utf16_lossy(&class[..n]).starts_with("Chrome_WidgetWin")
    }

    pub fn read_spot() -> Option<Spot> {
        let (hwnd, ..) = foreground();
        let known = SPOT.with(|s| s.borrow().as_ref().filter(|(h, _)| *h == hwnd).map(|(_, e)| e.clone()));
        if let Some(spot) = known.and_then(|e| unsafe { e.CurrentName() }.ok()).and_then(|name| place::parse_spot(&name.to_string())) {
            return Some(spot);
        }
        SPOT.with(|s| *s.borrow_mut() = None);
        let window = HWND(hwnd as *mut c_void);
        let mut class = [0u16; 64];
        let n = unsafe { GetClassNameW(window, &mut class) }.max(0) as usize;
        if !String::from_utf16_lossy(&class[..n]).starts_with("Chrome_WidgetWin") {
            return None;
        }
        let uia = automation()?;
        let item = unsafe {
            let id = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("status.editor.selection")).ok()?;
            uia.ElementFromHandle(window).ok()?.FindFirst(TreeScope_Descendants, &id).ok()?
        };
        let spot = place::parse_spot(&unsafe { item.CurrentName() }.ok()?.to_string())?;
        SPOT.with(|s| *s.borrow_mut() = Some((hwnd, item)));
        Some(spot)
    }

    /// The text around the cursor in the editor that has the keyboard, if it belongs to the
    /// process `pid`: from a Windows edit box (Notepad, WordPad) by its own messages, else
    /// through UI Automation's text pattern (what screen readers read). `spot`: also where the
    /// status bar says the cursor is, if it does.
    pub fn read_page(pid: u32, spot: bool) -> Read {
        if only("ZHU_TYPING_SIGHT", "screen") {
            return if foreground().1 == pid { Read::NoText } else { Read::Elsewhere };
        }
        let read = match read_edit_box(pid) {
            Read::NoText => read_by_automation(pid),
            read => read,
        };
        match (read, if spot { read_spot() } else { None }) {
            (Read::Text { page, whole: false, .. }, spot) => Read::Text { page, whole: false, spot },
            (Read::NoText, Some(spot)) => Read::Text { page: Page::default(), whole: false, spot: Some(spot) },
            (read, _) => read,
        }
    }

    /// A Windows edit box (class Edit, or RichEdit) with the keyboard: its text, and where its
    /// selection starts, both asked with the box's own messages (Windows carries them between
    /// processes). NoText when the keyboard is in something else.
    fn read_edit_box(pid: u32) -> Read {
        unsafe {
            let front = GetForegroundWindow();
            let mut owner = 0u32;
            let thread = GetWindowThreadProcessId(front, Some(&mut owner));
            if owner != pid {
                return Read::Elsewhere;
            }
            let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            if GetGUIThreadInfo(thread, &mut info).is_err() || info.hwndFocus.is_invalid() {
                return Read::NoText;
            }
            let focus = info.hwndFocus;
            let mut class = [0u16; 64];
            let n = GetClassNameW(focus, &mut class).max(0) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            if class == "Scintilla" {
                return read_scintilla(focus);
            }
            let rich = class.to_ascii_lowercase().starts_with("richedit");
            if class != "Edit" && !rich {
                return Read::NoText;
            }
            let ask = |msg: u32, w: usize, l: isize| -> Option<usize> {
                let mut result = 0usize;
                let ok = SendMessageTimeoutW(focus, msg, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, 500, Some(&mut result));
                (ok.0 != 0).then_some(result)
            };
            let Some(len) = ask(WM_GETTEXTLENGTH, 0, 0) else { return Read::Elsewhere };
            // EM_GETSEL answers in 16 bits: longer texts go the other way.
            if len > 0xFFFF {
                return Read::NoText;
            }
            let mut buf = vec![0u16; len + 1];
            let Some(got) = ask(WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize) else { return Read::Elsewhere };
            buf.truncate(got.min(len));
            let Some(sel) = ask(0x00B0 /* EM_GETSEL */, 0, 0) else { return Read::Elsewhere };
            let (start, end) = (sel & 0xFFFF, (sel >> 16) & 0xFFFF);
            // A RichEdit box counts a line break as one, but gives it as "\r\n".
            let units: Vec<u16> = if rich {
                let mut out = Vec::with_capacity(buf.len());
                let mut i = 0;
                while i < buf.len() {
                    if buf[i] == 13 && buf.get(i + 1) == Some(&10) {
                        out.push(13);
                        i += 2;
                    } else {
                        out.push(buf[i]);
                        i += 1;
                    }
                }
                out
            } else {
                buf
            };
            let (start, end) = (start.min(units.len()), end.max(start).min(units.len()));
            let text = |part: &[u16]| String::from_utf16_lossy(part);
            Read::Text { page: Page::new(&text(&units[..start]), &text(&units[end..])), whole: true, spot: None }
        }
    }

    /// The editing box of Notepad++ and the many editors built on the same part (Scintilla):
    /// its text by the message every Windows text box answers, and its selection by its own
    /// messages, which carry only numbers, so Windows takes them between programs. It counts
    /// places in bytes of UTF-8; other encodings are read only when the text is plain ASCII.
    fn read_scintilla(focus: HWND) -> Read {
        unsafe {
            let ask = |msg: u32, w: usize, l: isize| -> Option<usize> {
                let mut result = 0usize;
                let ok = SendMessageTimeoutW(focus, msg, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, 500, Some(&mut result));
                (ok.0 != 0).then_some(result)
            };
            let Some(len) = ask(WM_GETTEXTLENGTH, 0, 0) else { return Read::Elsewhere };
            if len > 4_000_000 {
                return Read::NoText;
            }
            let mut buf = vec![0u16; len + 1];
            let Some(got) = ask(WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize) else { return Read::Elsewhere };
            buf.truncate(got.min(len));
            let text = String::from_utf16_lossy(&buf);
            let (Some(start), Some(end), Some(codepage)) = (ask(2143 /* SCI_GETSELECTIONSTART */, 0, 0), ask(2145 /* SCI_GETSELECTIONEND */, 0, 0), ask(2137 /* SCI_GETCODEPAGE */, 0, 0))
            else {
                return Read::Elsewhere;
            };
            if codepage != 65001 && !text.is_ascii() {
                return Read::NoText;
            }
            let (start, end) = (start.min(text.len()), end.max(start).min(text.len()));
            if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                return Read::NoText;
            }
            Read::Text { page: Page::new(&text[..start], &text[end..]), whole: true, spot: None }
        }
    }

    fn read_by_automation(pid: u32) -> Read {
        let Some(uia) = automation() else { return Read::NoText };
        {
            unsafe {
                let Ok(element) = uia.GetFocusedElement() else { return Read::Elsewhere };
                // The keyboard may be in a helper process of the program (the page inside the
                // window of a program made from a browser): it is this program's as long as
                // its window is the one in front.
                if element.CurrentProcessId().ok() != Some(pid as i32) && foreground().1 != pid {
                    return Read::Elsewhere;
                }
                let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) else { return Read::NoText };
                let Ok(selection) = pattern.GetSelection() else { return Read::NoText };
                if selection.Length().unwrap_or(0) < 1 {
                    return Read::NoText;
                }
                let (Ok(caret), Ok(before), Ok(after)) = (selection.GetElement(0), pattern.DocumentRange(), pattern.DocumentRange()) else {
                    return Read::NoText;
                };
                if before.MoveEndpointByRange(TextPatternRangeEndpoint_End, &caret, TextPatternRangeEndpoint_Start).is_err()
                    || after.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &caret, TextPatternRangeEndpoint_End).is_err()
                {
                    return Read::NoText;
                }
                match (before.GetText(-1), after.GetText(-1)) {
                    (Ok(b), Ok(a)) => {
                        let page = Page::new(&b.to_string(), &a.to_string());
                        // A page in a program made from a browser (FlowOra, a code site) is told
                        // without its empty lines, and with the cursor's own line empty wherever
                        // the cursor is: that is not the page as it stands, and cannot be gone by
                        // (a picture of the window can). A text box that tells its lines as they
                        // are (VS Code's, for screen readers) says the line the cursor is in.
                        let line = caret.Clone().ok().and_then(|line| {
                            line.ExpandToEnclosingUnit(TextUnit_Line).ok()?;
                            line.GetText(-1).ok().map(|text| text.to_string())
                        });
                        let on_a_line = page.before.last().is_some_and(|c| *c != '\n');
                        let window = foreground().0;
                        if on_a_line && line.is_some_and(|l| l.trim_matches(['\r', '\n']).is_empty()) {
                            // Once seen, it holds for that window wherever the cursor is.
                            UNTRUE.with(|u| *u.borrow_mut() = Some(window));
                        }
                        if UNTRUE.with(|u| *u.borrow() == Some(window)) {
                            return Read::NoText;
                        }
                        Read::Text { page, whole: false, spot: None }
                    }
                    _ => Read::NoText,
                }
            }
        }
    }

    // ------------------------------------------------------------------ a picture of the editor

    thread_local! {
        /// Windows' text recognition, made once on the thread that looks (the worker).
        static READER: RefCell<Option<Option<OcrEngine>>> = const { RefCell::new(None) };
    }

    fn reader() -> Option<OcrEngine> {
        READER.with(|cell| {
            cell.borrow_mut()
                .get_or_insert_with(|| {
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    }
                    // Code is written in Latin letters: the English reader if Windows has it, else
                    // the one for the user's own language.
                    let english = Language::CreateLanguage(&windows::core::HSTRING::from("en-US")).and_then(|l| OcrEngine::TryCreateFromLanguage(&l));
                    english.or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages()).ok()
                })
                .clone()
        })
    }

    /// A picture of a window as it is drawn, whatever lies over it on the screen (ZHU's own window,
    /// say), and where the window is on the screen. Kept in memory only, for the moment it is
    /// looked at. None when Windows gives none (or only black).
    pub fn picture(hwnd: isize) -> Option<(Shot, (i32, i32))> {
        unsafe {
            let window = HWND(hwnd as *mut c_void);
            let mut rect = RECT::default();
            GetWindowRect(window, &mut rect).ok()?;
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            if !(60..=10000).contains(&w) || !(60..=10000).contains(&h) {
                return None;
            }
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let mut shot = None;
            if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                if !bits.is_null() {
                    let old = SelectObject(dc, bitmap.into());
                    // 2: also what the program draws with the graphics card (every modern editor).
                    if PrintWindow(window, dc, PRINT_WINDOW_FLAGS(2)).as_bool() {
                        let mut px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
                        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
                        shot = Some(Shot { w: w as usize, h: h as usize, px });
                    }
                    SelectObject(dc, old);
                }
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            let shot = shot.filter(|s| s.px.chunks_exact(4).step_by(97).any(|p| p[0] > 8 || p[1] > 8 || p[2] > 8))?;
            Some((shot, (rect.left, rect.top)))
        }
    }

    /// The words in a picture, read by Windows' own text recognition (on this computer, nothing
    /// is sent anywhere). None when Windows has no reader installed.
    pub fn words(shot: &Shot) -> Option<Vec<Word>> {
        let reader = reader()?;
        let writer = DataWriter::new().ok()?;
        writer.WriteBytes(&shot.px).ok()?;
        let buffer = writer.DetachBuffer().ok()?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, shot.w as i32, shot.h as i32).ok()?;
        let result = reader.RecognizeAsync(&bitmap).ok()?.join().ok()?;
        let mut out = Vec::new();
        for line in result.Lines().ok()? {
            for word in line.Words().ok()? {
                let (Ok(text), Ok(r)) = (word.Text(), word.BoundingRect()) else { continue };
                out.push(Word { text: text.to_string(), x: r.X, y: r.Y, w: r.Width, h: r.Height });
            }
        }
        Some(out)
    }

    /// Where Windows says the text cursor of the window in front is, in a picture of the window
    /// whose corner is at `origin`: the system's own cursor (Notepad and the like), or what the
    /// program tells screen magnifiers (browsers, and editors made from one, like VS Code).
    /// Programs that draw everything themselves (the JetBrains IDEs, Sublime Text) say nothing.
    pub fn caret(origin: (i32, i32)) -> Option<Caret> {
        if only("ZHU_TYPING_CARET", "pixels") {
            return None;
        }
        unsafe {
            let front = GetForegroundWindow();
            let thread = GetWindowThreadProcessId(front, None);
            let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            GetGUIThreadInfo(thread, &mut info).ok()?;
            let at = |x: i32, y: i32, height: i32| Caret { x: (x - origin.0) as f32, top: (y - origin.1) as f32, height: height as f32 };
            let own = info.rcCaret;
            if !info.hwndCaret.is_invalid() && own.bottom > own.top {
                let mut point = POINT { x: own.left, y: own.top };
                if ClientToScreen(info.hwndCaret, &mut point).as_bool() {
                    return Some(at(point.x, point.y, own.bottom - own.top));
                }
            }
            for window in [info.hwndFocus, front] {
                if window.is_invalid() {
                    continue;
                }
                let mut raw: *mut c_void = std::ptr::null_mut();
                if AccessibleObjectFromWindow(window, OBJID_CARET.0 as u32, &IAccessible::IID, &mut raw).is_err() || raw.is_null() {
                    continue;
                }
                let told = IAccessible::from_raw(raw);
                let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
                if told.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(0i32)).is_ok() && h > 0 {
                    return Some(at(x, y, h));
                }
            }
            None
        }
    }

    /// Ctrl, Alt or a Windows key is held: the key is part of a shortcut.
    pub fn chord_down() -> bool {
        [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(is_down)
    }

    /// Ctrl is held, without Alt or a Windows key.
    pub fn ctrl_only() -> bool {
        is_down(VK_CONTROL) && ![VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(is_down)
    }

    /// A Windows key is held.
    pub fn win_down() -> bool {
        is_down(VK_LWIN) || is_down(VK_RWIN)
    }

    /// Alt is held, without Ctrl or a Windows key.
    pub fn alt_only() -> bool {
        is_down(VK_MENU) && ![VK_CONTROL, VK_LWIN, VK_RWIN].into_iter().any(is_down)
    }

    /// The windows a mouse button was pressed in since they were last asked about (the mouse
    /// hook below notes them: the program window under the pointer, as `foreground` names it).
    static CLICKED: Mutex<Vec<isize>> = Mutex::new(Vec::new());

    /// A mouse button was pressed in this window since this was last asked. Presses elsewhere
    /// (in ZHU, on the taskbar, in another program) do not move this window's cursor.
    pub fn clicked_in(hwnd: isize) -> bool {
        let mut clicked = CLICKED.lock().unwrap_or_else(|e| e.into_inner());
        let before = clicked.len();
        clicked.retain(|h| *h != hwnd);
        clicked.len() != before
    }

    /// The file name of a process's program ("Code.exe").
    pub fn process_exe(pid: u32) -> Option<String> {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
            let _ = CloseHandle(process);
            named.ok()?;
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            path.rsplit(['\\', '/']).next().map(str::to_string)
        }
    }

    unsafe fn token_elevated(process: HANDLE) -> Option<bool> {
        let mut token = HANDLE::default();
        unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let read = unsafe {
            GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut len,
            )
        };
        let _ = unsafe { CloseHandle(token) };
        read.ok()?;
        Some(elevation.TokenIsElevated != 0)
    }

    /// The process runs with more rights than ZHU, so Windows would drop the keys ZHU types into
    /// it. A process whose rights cannot be read is taken for one.
    pub fn more_rights_than_zhu(pid: u32) -> bool {
        static SELF: OnceLock<bool> = OnceLock::new();
        if *SELF.get_or_init(|| unsafe { token_elevated(GetCurrentProcess()) }.unwrap_or(false)) {
            return false;
        }
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
            let elevated = token_elevated(process).unwrap_or(true);
            let _ = CloseHandle(process);
            elevated
        }
    }

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        let extended = matches!(vk, VK_HOME | VK_END | VK_DELETE | VK_LEFT | VK_RIGHT | VK_UP);
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: MARK,
                },
            },
        }
    }

    fn unit(code: u16, up: bool) -> INPUT {
        let mut flags = KEYEVENTF_UNICODE;
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: code, dwFlags: flags, time: 0, dwExtraInfo: MARK } },
        }
    }

    fn nav(n: Nav) -> VIRTUAL_KEY {
        match n {
            Nav::Enter => VK_RETURN,
            Nav::Home => VK_HOME,
            Nav::End => VK_END,
            Nav::Escape => VK_ESCAPE,
            Nav::Backspace => VK_BACK,
            Nav::Delete => VK_DELETE,
            Nav::Left => VK_LEFT,
            Nav::Up => VK_UP,
            Nav::Right => VK_RIGHT,
        }
    }

    /// The key, and whether Shift goes with it, that makes this character in the keyboard layout
    /// as it is now (Caps Lock included). None for a character the layout has no plain key for
    /// (it needs AltGr, or a dead key, or is not on the keyboard at all) and for a tab.
    fn stroke(c: char, layout: HKL, caps: bool) -> Option<(VIRTUAL_KEY, bool)> {
        // A tab is the character, never the Tab key (which indents or accepts a completion).
        if c == '\t' || (c as u32) > 0xFFFF {
            return None;
        }
        let found = unsafe { VkKeyScanExW(c as u16, layout) };
        if found == -1 {
            return None;
        }
        let vk = (found as u16) & 0xFF;
        let modifiers = ((found as u16) >> 8) & 0xFF;
        // Needs Ctrl or Alt (AltGr): ZHU never presses those, they make shortcuts.
        if modifiers & !1 != 0 {
            return None;
        }
        let scan = unsafe { MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_VSC, Some(layout)) };
        // What the key really makes, with or without Shift, as things stand.
        let makes = |shift: bool| {
            let mut state = [0u8; 256];
            if shift {
                state[VK_SHIFT.0 as usize] = 0x80;
            }
            if caps {
                state[VK_CAPITAL.0 as usize] = 0x01;
            }
            let mut out = [0u16; 8];
            // Flag 4: leave the keyboard's dead-key state alone.
            let n = unsafe { ToUnicodeEx(vk as u32, scan, &state, &mut out, 4, Some(layout)) };
            n == 1 && out[0] == c as u16
        };
        let shift = modifiers & 1 != 0;
        if makes(shift) {
            Some((VIRTUAL_KEY(vk), shift))
        } else if makes(!shift) {
            Some((VIRTUAL_KEY(vk), !shift))
        } else {
            None
        }
    }

    /// The keyboard layout of the window in front.
    fn front_layout() -> HKL {
        let (_, _, thread) = foreground();
        unsafe { GetKeyboardLayout(thread) }
    }

    /// Types the keys, in order, as one piece. False when Windows did not take them all.
    ///
    /// Characters are typed as the keys that make them (with Shift as needed), exactly as a
    /// keyboard would: editors take those like real typing. Only a character the keyboard has no
    /// plain key for is sent as the character itself (a Unicode "packet"), which some programs
    /// (Windows 11's Notepad) mix up when they come quickly, so each such one goes alone.
    pub fn send(keys: &[Key]) -> bool {
        send_with(keys, false)
    }

    /// The same. `bare`: when the user holds no Shift, none is let go of first. (A JetBrains IDE
    /// takes every key event, also the letting go of a Shift that was not held, as new input,
    /// and may then drop the key before it.)
    pub fn send_with(keys: &[Key], bare: bool) -> bool {
        if keys.is_empty() {
            return true;
        }
        let layout = front_layout();
        let caps = CAPS_ON.load(Ordering::SeqCst);
        // Shift is set for every key as that key needs it, whatever the user's own Shift is doing
        // at that moment (a Shift let go just as a "&" was typed made a "7"). A batch reaches the
        // program in one piece, never mixed with the user's keys. In the end ZHU lets go of its
        // Shift; the user's own, if still held, counts again at their next Shift press.
        // Shift state as typed so far in this batch: None, not known (the user's).
        let mut shift: Option<bool> = if bare && !shift_held() && !is_down(VK_SHIFT) { Some(false) } else { None };
        let mut batches: Vec<Vec<INPUT>> = vec![Vec::new()];
        fn set_shift(want: bool, shift: &mut Option<bool>, out: &mut Vec<INPUT>) {
            if *shift == Some(want) {
                return;
            }
            if want {
                out.push(key(VK_LSHIFT, false));
            } else {
                out.push(key(VK_LSHIFT, true));
                out.push(key(VK_RSHIFT, true));
            }
            *shift = Some(want);
        }
        for k in keys {
            let out = batches.last_mut().expect("one batch at least");
            match *k {
                Key::Text(c) => match stroke(c, layout, caps) {
                    Some((vk, needs)) => {
                        set_shift(needs, &mut shift, out);
                        out.push(key(vk, false));
                        out.push(key(vk, true));
                    }
                    None => {
                        set_shift(false, &mut shift, out);
                        let mut buf = [0u16; 2];
                        let mut packet = Vec::new();
                        for code in c.encode_utf16(&mut buf) {
                            packet.push(unit(*code, false));
                            packet.push(unit(*code, true));
                        }
                        batches.push(packet);
                        batches.push(Vec::new());
                    }
                },
                Key::Tap(n) => {
                    set_shift(false, &mut shift, out);
                    out.push(key(nav(n), false));
                    out.push(key(nav(n), true));
                }
                Key::ShiftTap(n) => {
                    set_shift(true, &mut shift, out);
                    out.push(key(nav(n), false));
                    out.push(key(nav(n), true));
                }
            }
        }
        if shift == Some(true) {
            batches.last_mut().expect("one batch at least").push(key(VK_LSHIFT, true));
        }
        let mut ok = true;
        let many = batches.iter().filter(|b| !b.is_empty()).count() > 1;
        for batch in batches.iter().filter(|b| !b.is_empty()) {
            let sent = unsafe { SendInput(batch, std::mem::size_of::<INPUT>() as i32) };
            ok &= sent as usize == batch.len();
            if many {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        ok
    }

    // ------------------------------------------------------------------ the hook

    /// The hook's thread while it runs (0: no hook).
    static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);

    pub fn hook_running() -> bool {
        HOOK_THREAD.load(Ordering::SeqCst) != 0
    }

    /// Starts the keyboard hook on a thread of its own (it only runs while code is ready to type).
    pub fn start_hook() -> bool {
        if hook_running() {
            return true;
        }
        let (ready, started) = mpsc::channel();
        std::thread::spawn(move || hook_thread(ready));
        started.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
    }

    pub fn stop_hook() {
        let thread = HOOK_THREAD.swap(0, Ordering::SeqCst);
        if thread != 0 {
            unsafe {
                let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn hook_thread(ready: mpsc::Sender<bool>) {
        unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
            let module = GetModuleHandleW(None).ok();
            let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), module.map(|m| m.into()), 0) else {
                let _ = ready.send(false);
                return;
            };
            // The mouse too, to know when a button is pressed in the editor: a click is the one
            // thing that moves the cursor without a key. Without it typing still works.
            CLICKED.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module.map(|m| m.into()), 0).ok();
            // A Shift already held, and Caps Lock, when the hook starts.
            CAPS_ON.store(GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0, Ordering::SeqCst);
            HELD_LSHIFT.store(is_down(VK_LSHIFT), Ordering::SeqCst);
            HELD_RSHIFT.store(is_down(VK_RSHIFT), Ordering::SeqCst);
            HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
            let _ = ready.send(true);
            // Windows calls the hook from this loop; WM_QUIT ends it.
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(hook);
            if let Some(mouse) = mouse {
                let _ = UnhookWindowsHookEx(mouse);
            }
        }
    }

    /// Called by Windows for everything the mouse does, on the hook's thread: only a button
    /// going down is looked at, and only which program window it went down in. Nothing is kept
    /// from the program, and where the pointer is is not recorded.
    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let under = unsafe { WindowFromPoint(info.pt) };
            let root = unsafe { GetAncestor(under, GA_ROOTOWNER) };
            let window = if root.is_invalid() { under } else { root }.0 as isize;
            if window != 0 {
                let mut clicked = CLICKED.lock().unwrap_or_else(|e| e.into_inner());
                if !clicked.contains(&window) && clicked.len() < 64 {
                    clicked.push(window);
                }
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// Called by Windows for every key, on the hook's thread. Must be quick and never panic.
    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let ours = info.dwExtraInfo == MARK;
            let injected = ours || (info.flags.0 & (LLKHF_INJECTED.0 | LLKHF_LOWER_IL_INJECTED.0) != 0 && !test_mode());
            let message = wparam.0 as u32;
            let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
            let up = message == WM_KEYUP || message == WM_SYSKEYUP;
            if !injected && (down || up) {
                match VIRTUAL_KEY(info.vkCode as u16) {
                    VK_LSHIFT => HELD_LSHIFT.store(down, Ordering::SeqCst),
                    VK_RSHIFT => HELD_RSHIFT.store(down, Ordering::SeqCst),
                    VK_CAPITAL if down => {
                        CAPS_ON.fetch_xor(true, Ordering::SeqCst);
                    }
                    _ => {}
                }
            }
            // Keys typed by a program (ZHU's own included) are never taken.
            if !injected && (down || up) && super::super::on_key(info.vkCode, down) {
                return LRESULT(1);
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }
}

#[cfg(not(windows))]
mod imp {
    use crate::typeahead::plan::Key;

    pub fn test_mode() -> bool {
        false
    }
    pub fn foreground() -> (isize, u32, u32) {
        (0, 0, 0)
    }
    pub fn makes_char(_vk: u32, _thread: u32) -> bool {
        false
    }
    pub fn clipboard_seq() -> u32 {
        0
    }
    pub fn clipboard_written_in_zhu() -> bool {
        false
    }
    pub fn shift_held() -> bool {
        false
    }
    pub fn ctrl_only() -> bool {
        false
    }
    pub fn clicked_in(_hwnd: isize) -> bool {
        false
    }
    pub fn win_down() -> bool {
        false
    }
    pub fn alt_only() -> bool {
        false
    }
    pub fn read_spot() -> Option<crate::typeahead::place::Spot> {
        None
    }
    pub fn may_have_spot() -> bool {
        false
    }
    pub fn read_page(_pid: u32, _spot: bool) -> crate::typeahead::session::Read {
        crate::typeahead::session::Read::NoText
    }
    pub fn picture(_hwnd: isize) -> Option<(crate::typeahead::screen::Shot, (i32, i32))> {
        None
    }
    pub fn words(_shot: &crate::typeahead::screen::Shot) -> Option<Vec<crate::typeahead::screen::Word>> {
        None
    }
    pub fn caret(_origin: (i32, i32)) -> Option<crate::typeahead::screen::Caret> {
        None
    }
    pub fn chord_down() -> bool {
        false
    }
    pub fn process_exe(_pid: u32) -> Option<String> {
        None
    }
    pub fn more_rights_than_zhu(_pid: u32) -> bool {
        false
    }
    pub fn send_with(keys: &[Key], _bare: bool) -> bool {
        send(keys)
    }

    pub fn send(_keys: &[Key]) -> bool {
        false
    }
    pub fn hook_running() -> bool {
        false
    }
    pub fn start_hook() -> bool {
        false
    }
    pub fn stop_hook() {}
}

pub use imp::*;
