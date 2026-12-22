//! Typing copied code: code copied in ZHU is typed into an editor by whatever keys the user presses.
//!
//! Copy a code block in ZHU, click in Notepad or a code editor and type anything: each key types the
//! next character of the code (or word, or line, or all of it: Settings), whichever key it is.
//!
//! Only copies made in ZHU count, and only code:
//!   * ZHU's Copy buttons and Ctrl+C in ZHU's page go through `clipboard_copy`, which writes the
//!     clipboard here and says what it is: a code block (or a selection inside one) is code, every
//!     other copy is text. Windows counts every change of the clipboard (its sequence number), so
//!     what ZHU wrote is known by that number.
//!   * A copy inside a chat website in ZHU (ChatGPT, Claude, …) is seen as a change of the
//!     clipboard while ZHU is in front and its own page does not have the keyboard, written by
//!     the browser inside ZHU (the clipboard's owner is WebView2's process, which ZHU started). Those pages
//!     are not ZHU's, so their text is judged: only text that is clearly code (classify.rs) is
//!     made ready to type.
//!   * Anything copied outside ZHU never is. And any later copy, here or anywhere, ends it: the
//!     clipboard no longer holds the code (checked by its number, then by its text).
//!
//! Where it types: by itself only into Notepad, WordPad and the code editors ZHU knows, and only
//! once a letter, digit or sign is pressed there. A browser, a terminal or any other program
//! (where you may be writing a message) only after the "Type the copied code" shortcut is
//! pressed in it. Once typing has begun it stays with that window: keys elsewhere are their own.
//! Never into ZHU, and never into a program running as administrator (Windows would drop the keys).
//!
//! What the keys do meanwhile: nothing the user presses reaches the editor, so nothing but the
//! code is ever typed. A key that makes a character starts it; from then on every key (arrows,
//! Delete, F-keys and a single Esc too, which would otherwise move the cursor or delete code in
//! the middle of it) types the next piece. Only shortcuts (with Ctrl, Alt or the Windows key),
//! Shift and the like work as usual; Backspace takes back what the last step typed; Esc twice
//! pauses (the shortcut resumes). When all of it is typed, the keys the user is still pressing
//! are kept from the editor until they stop for a moment (1.5 s). It ends when all of it is
//! typed, when it is cancelled (the shortcut, or the ✕ in ZHU's title bar), after three minutes
//! unused, and when something else is copied; a key pressed after a copy elsewhere types
//! nothing.
//!
//! How: a low-level keyboard hook (win.rs), on a thread of its own and only while code is ready,
//! takes the user's key and hands what to type to a worker thread, which types it with SendInput.
//! The hook never waits for typing (Windows passes keys on past a hook that is slow), and ignores
//! keys typed by programs, so ZHU's own typing never triggers more. What to press for the code in
//! each editor is worked out in plan.rs.

mod classify;
mod place;
mod plan;
mod screen;
mod session;
mod win;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_clipboard_manager::ClipboardExt;

use place::Place;
use plan::{Key, Unit};
use screen::{Around, Bar, Caret, Look, Seen, Shot, View, Word};
use session::{key_class, AppInfo, AppKind, Ask, Ctx, Decision, EditorChoice, Found, KeyClass, Read, Runout, Session, Source};

/// Ready code that nobody started typing ends after this long; once started, after `IDLE_MS`.
const UNUSED_MS: u64 = 3 * 60 * 1000;
const IDLE_MS: u64 = 15 * 60 * 1000;
/// Pace of typing it all in one go: per character, and per line break (editors indent then).
const BURST_CHAR_MS: u64 = 8;
const BURST_LINE_MS: u64 = 30;

static APP: OnceLock<AppHandle> = OnceLock::new();
static TX: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();
static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// Just after the code was typed in full: the keys the user still presses (session.rs, `Runout`).
static RUNOUT: Mutex<Option<Runout>> = Mutex::new(None);

/// Settings → Typing copied code.
static ENABLED: AtomicBool = AtomicBool::new(true);
static UNIT: AtomicU8 = AtomicU8::new(0);
static EDITOR: AtomicU8 = AtomicU8::new(0);

/// Held while ZHU writes the clipboard and notes the number Windows gave that.
static WRITE_LOCK: Mutex<()> = Mutex::new(());
/// The clipboard's number after ZHU last wrote it, and after the last copy in a chat website.
static OWN_SEQ: AtomicU32 = AtomicU32::new(0);
static CHAT_SEQ: AtomicU32 = AtomicU32::new(0);
/// ZHU's own page has the keyboard (else, with ZHU in front, a chat website has it).
static PAGE_FOCUSED: AtomicBool = AtomicBool::new(true);
/// Keys taken from the user whose release is taken too (else the program would see only that).
static SWALLOWED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// In test mode (win::test_mode), what each key did, written to the log by the worker.
static TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn trace(line: impl FnOnce() -> String) {
    if win::test_mode() {
        lock(&TRACE).push(line());
    }
}

/// The window last asked about, and what program it is.
static APP_CACHE: Mutex<Option<(isize, u32, AppInfo)>> = Mutex::new(None);

enum Cmd {
    Type { keys: Vec<Key>, from: usize, to: usize, verify: bool },
    Burst,
    /// Find the place in the code again from the editor's text, then type what was pressed.
    Sync,
    /// The place is not known (session.rs, `Decision::Lost`).
    Lost,
    /// Something the page shows changed.
    Changed,
    /// The "Type the copied code" shortcut, with the window in front when it was pressed.
    TypeHere { fg: isize, pid: u32 },
    Wake,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn send(cmd: Cmd) {
    if let Some(tx) = TX.get() {
        let _ = lock(tx).send(cmd);
    }
}

fn unit() -> Unit {
    match UNIT.load(Ordering::Relaxed) {
        1 => Unit::Word,
        2 => Unit::Line,
        3 => Unit::All,
        _ => Unit::Char,
    }
}

fn editor() -> EditorChoice {
    match EDITOR.load(Ordering::Relaxed) {
        1 => EditorChoice::Plain,
        2 => EditorChoice::Code,
        _ => EditorChoice::Auto,
    }
}

fn log(message: &str) {
    if let Some(app) = APP.get() {
        crate::shell_log(app, "typing", message);
    }
}

// ------------------------------------------------------------------ what the page is told

#[derive(Serialize, Clone)]
pub struct Status {
    /// "idle", "armed" (ready, nothing typed yet), "typing", "paused" or "lost" (nothing is typed
    /// until the place in the code is known again).
    state: &'static str,
    typed: usize,
    total: usize,
    lines: usize,
    chars: usize,
    language: Option<String>,
    source: Option<&'static str>,
    /// The program it types into, once that is known.
    target: Option<String>,
    enabled: bool,
}

#[derive(Serialize, Clone)]
struct Notice {
    /// armed, done, cancelled, replaced, expired, elevated, click_editor, nothing, off, here,
    /// lost (the page does not say where typing stands), blind (the editor cannot be read and the
    /// user changed its text).
    kind: &'static str,
    app: Option<String>,
}

#[derive(Serialize, Clone)]
struct Payload {
    status: Status,
    notice: Option<Notice>,
}

fn status() -> Status {
    let enabled = ENABLED.load(Ordering::Relaxed);
    match lock(&SESSION).as_ref() {
        None => Status { state: "idle", typed: 0, total: 0, lines: 0, chars: 0, language: None, source: None, target: None, enabled },
        Some(s) => Status {
            state: s.state(),
            typed: s.pos,
            total: s.steps.len(),
            lines: s.lines,
            chars: s.chars,
            language: s.language.clone(),
            source: Some(s.source.id()),
            target: s.target.as_ref().map(|t| t.app.clone()),
            enabled,
        },
    }
}

fn notice(kind: &'static str, app: Option<String>) -> Option<Notice> {
    Some(Notice { kind, app })
}

fn emit(notice: Option<Notice>) {
    if let Some(app) = APP.get() {
        let _ = app.emit("zhu://typing", Payload { status: status(), notice });
    }
}

/// Ends the ready code, if any, and says why.
fn disarm(kind: &'static str) {
    let had = lock(&SESSION).take();
    if let Some(s) = had {
        log(&format!("ended: {kind} ({} of {} steps typed)", s.pos, s.steps.len()));
        emit(notice(kind, s.target.map(|t| t.app)));
        send(Cmd::Wake);
    }
}

/// Makes code ready to type. False when there is nothing to type.
fn arm(clipboard_text: String, seq: u32, source: Source, language: Option<String>, announce: bool) -> bool {
    let code = classify::clean(&clipboard_text);
    if code.trim().is_empty() {
        return false;
    }
    let language = language.filter(|l| !l.is_empty()).or_else(|| classify::unfence(&clipboard_text).and_then(|(_, l)| l));
    let session = Session::new(&code, clipboard_text, seq, source, language, now_ms());
    log(&format!("ready: {} lines from {}", session.lines, source.id()));
    *lock(&SESSION) = Some(session);
    *lock(&RUNOUT) = None;
    send(Cmd::Wake);
    if announce {
        emit(notice("armed", None));
    }
    true
}

fn same_text(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

fn read_clipboard() -> Option<String> {
    APP.get()?.clipboard().read_text().ok()
}

/// What program a window belongs to (remembered for the window last asked about).
fn app_for(hwnd: isize, pid: u32) -> AppInfo {
    let mut cache = lock(&APP_CACHE);
    if let Some((h, p, info)) = cache.as_ref() {
        if *h == hwnd && *p == pid {
            return info.clone();
        }
    }
    let exe = win::process_exe(pid).unwrap_or_default();
    let info = session::app_info(&exe, win::more_rights_than_zhu(pid));
    *cache = Some((hwnd, pid, info.clone()));
    info
}

// ------------------------------------------------------------------ the hook's side

/// Every key the user presses while the hook runs. True: nobody else gets it.
pub(crate) fn on_key(vk: u32, down: bool) -> bool {
    let kept = on_key_inner(vk, down);
    trace(|| format!("{} {vk:#04x} {} -> {}", now_ms(), if down { "down" } else { "up" }, if kept { "kept" } else { "passed" }));
    kept
}

fn on_key_inner(vk: u32, down: bool) -> bool {
    if !down {
        let mut swallowed = lock(&SWALLOWED);
        return match swallowed.iter().position(|v| *v == vk) {
            Some(i) => {
                swallowed.swap_remove(i);
                true
            }
            None => false,
        };
    }
    if !ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    let (fg, pid, thread) = win::foreground();
    let class = key_class(vk, win::makes_char(vk, thread));
    if class == KeyClass::Modifier {
        return false;
    }
    let now = now_ms();
    let chord = win::chord_down();
    // The code was typed in full a moment ago, and the user is still typing: those keys go nowhere.
    {
        let mut runout = lock(&RUNOUT);
        if let Some(r) = runout.as_mut() {
            let r_before = *r;
            let result = r.on_key(class, fg, chord, now);
            trace(|| format!("  runout {r_before:?} fg={fg} chord={chord} class={class:?} -> {result:?}"));
            match result {
                Some(keep) => {
                    if keep {
                        lock(&SWALLOWED).push(vk);
                    }
                    return keep;
                }
                None => *runout = None,
            }
        }
    }
    let fg_is_zhu = pid == std::process::id();
    let app = (!fg_is_zhu && fg != 0).then(|| app_for(fg, pid));
    let ctx = Ctx {
        fg,
        pid,
        fg_is_zhu,
        app: app.as_ref(),
        clipboard_seq: win::clipboard_seq(),
        chord,
        vk,
        ctrl: win::ctrl_only(),
        win: win::win_down(),
        alt: win::alt_only(),
        shift: win::shift_held(),
        clicked: fg != 0 && win::clicked_in(fg),
        unit: unit(),
        editor: editor(),
        now,
    };
    let (decision, ended_in) = match lock(&SESSION).as_mut() {
        Some(s) => {
            let decision = s.on_key(class, &ctx);
            // This key typed the last piece: from now on the user's keys are the run-out's, at
            // once (the worker that types is a few keys behind when the user types fast, and
            // ends typing only when it gets there).
            let last = matches!(decision, Decision::Type { .. }) && s.done() && !s.playing;
            trace(|| format!("  session pos={}/{} fg={fg} target={:?} class={class:?} -> {decision:?}", s.pos, s.steps.len(), s.target.as_ref().map(|t| t.hwnd)));
            (decision, if last { s.target.as_ref().map(|t| t.hwnd) } else { None })
        }
        None => {
            trace(|| format!("  no session, class={class:?}"));
            (Decision::Pass, None)
        }
    };
    if let Some(hwnd) = ended_in {
        *lock(&RUNOUT) = Some(Runout::new(hwnd, now));
    }
    let swallow = |vk: u32| lock(&SWALLOWED).push(vk);
    match decision {
        Decision::Pass => false,
        Decision::SwallowChanged => {
            swallow(vk);
            send(Cmd::Changed);
            true
        }
        Decision::Swallow => {
            swallow(vk);
            true
        }
        Decision::Type { keys, from, to, verify } => {
            swallow(vk);
            send(Cmd::Type { keys, from, to, verify });
            true
        }
        Decision::Burst => {
            swallow(vk);
            send(Cmd::Burst);
            true
        }
        Decision::Sync => {
            swallow(vk);
            send(Cmd::Sync);
            true
        }
        Decision::Lost => {
            swallow(vk);
            send(Cmd::Lost);
            true
        }
    }
}

// ------------------------------------------------------------------ the worker

fn worker(rx: mpsc::Receiver<Cmd>) {
    let mut seen = win::clipboard_seq();
    let mut release_by: Option<u64> = None;
    let mut calibrate_at = 0;
    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(cmd) => handle(cmd),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        check_clipboard(&mut seen);
        let lines: Vec<String> = std::mem::take(&mut *lock(&TRACE));
        if !lines.is_empty() {
            if let Some(dir) = APP.get().and_then(|app| tauri::Manager::path(app).app_local_data_dir().ok()) {
                use std::io::Write;
                let path = dir.join("data").join("logs").join("typing-trace.log");
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(f, "{}", lines.join("\n"));
                }
            }
        }
        // A code editor the user may be about to type in: its status bar is found beforehand (its
        // tree for other programs is made at the first question).
        if lock(&SESSION).as_ref().is_some_and(|s| s.target.is_none()) && code_editor_in_front() {
            win::read_spot();
        }
        calibrate(&mut calibrate_at);
        expire();
        sync_hook(&mut release_by);
    }
}

fn handle(cmd: Cmd) {
    match cmd {
        Cmd::Type { keys, from, to, verify } => {
            // The clipboard changed since the code was copied: type only if it still holds the
            // code. If not, the key that asked goes nowhere and typing ends.
            if verify && !still_holds_code() {
                {
                    let mut guard = lock(&SESSION);
                    if let Some(s) = guard.as_mut() {
                        if s.pos == to {
                            s.pos = from;
                        }
                    }
                }
                disarm("replaced");
                return;
            }
            if from == 0 && to > 0 {
                begin();
            }
            let ok = type_keys(&keys);
            after_typing(ok, from, to);
        }
        Cmd::Burst => burst(),
        Cmd::Sync => sync(),
        Cmd::Lost => say_lost(true),
        Cmd::Changed => emit(None),
        Cmd::TypeHere { fg, pid } => type_here(fg, pid),
        Cmd::Wake => {}
    }
}

/// A JetBrains IDE works out what a key that is not a character does (an arrow, Enter, Delete,
/// Home) in the background, and gives that up when the next key arrives before it is done: keys
/// that come in one burst are dropped there, one line break in ten when the IDE is busy
/// (measured in IntelliJ IDEA; characters are never dropped, and with this long between the
/// keys none was in thousands). So each such key goes alone there, this long before the next.
const JET_GAP_MS: u64 = 30;
/// When the last key that is not a character was typed into a JetBrains IDE.
static LAST_ACTION_KEY: AtomicU64 = AtomicU64::new(0);

/// Types the keys into the window typing is in.
fn type_keys(keys: &[Key]) -> bool {
    let paced = lock(&SESSION).as_ref().is_some_and(|s| s.profile() == plan::Profile::Jet);
    if !paced {
        return win::send(keys);
    }
    let mut at = 0;
    while at < keys.len() {
        // Characters go together; any other key alone, and nothing right behind it.
        let text = keys[at..].iter().take_while(|k| matches!(k, Key::Text(_))).count();
        let end = at + text.max(1);
        let wait = (LAST_ACTION_KEY.load(Ordering::SeqCst) + JET_GAP_MS).saturating_sub(now_ms());
        if wait > 0 {
            std::thread::sleep(Duration::from_millis(wait.min(JET_GAP_MS)));
        }
        if !win::send_with(&keys[at..end], true) {
            return false;
        }
        if text == 0 {
            LAST_ACTION_KEY.store(now_ms(), Ordering::SeqCst);
        }
        at = end;
    }
    true
}

/// Whether the clipboard still holds the code that is being typed (written again with the same
/// text, by a clipboard manager say); its new number is noted then.
fn still_holds_code() -> bool {
    let _writing = lock(&WRITE_LOCK);
    let seq = win::clipboard_seq();
    let text = read_clipboard();
    let mut guard = lock(&SESSION);
    let Some(s) = guard.as_mut() else { return false };
    if s.clipboard_seq == seq {
        return true;
    }
    if text.as_deref().is_some_and(|t| same_text(t, &s.clipboard_text)) {
        s.clipboard_seq = seq;
        return true;
    }
    false
}

/// All of the code is typed: it ends, and the keys the user is still pressing are kept from the
/// editor until they stop for a moment.
fn finish(session: Session) -> Option<String> {
    if let Some(t) = session.target.as_ref() {
        *lock(&RUNOUT) = Some(Runout::new(t.hwnd, now_ms()));
    }
    session.target.map(|t| t.app)
}

/// After keys were typed: undo the step if Windows refused them, end when all is typed.
fn after_typing(ok: bool, from: usize, to: usize) {
    let mut done = None;
    let mut refused = None;
    {
        let mut guard = lock(&SESSION);
        if let Some(s) = guard.as_mut() {
            if !ok {
                if s.pos == to {
                    s.pos = from;
                }
                s.paused = true;
                s.playing = false;
                refused = Some(s.target.as_ref().map(|t| t.app.clone()));
            } else if s.done() && !s.playing {
                done = guard.take().map(finish);
            }
        }
    }
    if let Some(app) = refused {
        log("Windows did not take the typed keys");
        emit(notice("elevated", app));
    } else if let Some(app) = done {
        log("all of it typed");
        emit(notice("done", app));
    } else {
        emit(None);
    }
}

/// Types the rest of the code in one go, a step at a time, as long as its window is in front,
/// nothing paused or ended it, and Windows takes the keys.
fn burst() {
    if lock(&SESSION).as_ref().is_some_and(|s| s.pos == 0) {
        begin();
    }
    let mut last_emit = 0u64;
    loop {
        let (keys, from, pause) = {
            let mut guard = lock(&SESSION);
            let Some(s) = guard.as_mut() else { return };
            if !s.playing || s.paused || s.done() {
                break;
            }
            if s.target.as_ref().map(|t| t.hwnd) != Some(win::foreground().0) {
                // Another window came in front: stop there (the shortcut goes on).
                s.playing = false;
                s.paused = true;
                break;
            }
            if s.needs_sync && s.pos > 0 {
                // A hole was filled, or the user clicked: the next key looks first.
                s.playing = false;
                break;
            }
            let (keys, from, _) = s.advance_by(1, Unit::Char);
            let line = matches!(s.steps[from], plan::Step::Newline { .. });
            (keys, from, if line { BURST_LINE_MS } else { BURST_CHAR_MS })
        };
        if !type_keys(&keys) {
            let to = lock(&SESSION).as_ref().map_or(from, |s| s.pos);
            after_typing(false, from, to);
            return;
        }
        if now_ms() >= last_emit + 120 {
            last_emit = now_ms();
            emit(None);
        }
        std::thread::sleep(Duration::from_millis(pause));
    }
    let done = {
        let mut guard = lock(&SESSION);
        match guard.as_mut() {
            Some(s) => {
                s.playing = false;
                if s.done() {
                    guard.take().map(finish)
                } else {
                    None
                }
            }
            None => None,
        }
    };
    match done {
        Some(app) => emit(notice("done", app)),
        None => emit(None),
    }
}

/// Something was copied: if it is not the ready code, the code is no longer wanted; and a copy
/// inside a chat website in ZHU that is clearly code becomes ready to type.
fn check_clipboard(seen: &mut u32) {
    if win::clipboard_seq() == *seen {
        return;
    }
    let guard = lock(&WRITE_LOCK);
    let seq = win::clipboard_seq();
    *seen = seq;
    let own = seq == OWN_SEQ.load(Ordering::SeqCst);
    let armed = lock(&SESSION).as_ref().map(|s| s.clipboard_seq);
    let (_, pid, _) = win::foreground();
    let in_chat = !own
        && ENABLED.load(Ordering::Relaxed)
        && pid == std::process::id()
        && !PAGE_FOCUSED.load(Ordering::SeqCst)
        && win::clipboard_written_in_zhu();
    if armed.map_or(true, |a| a == seq) && !in_chat {
        return;
    }
    let text = read_clipboard();
    drop(guard);
    let mut ended = false;
    {
        let mut session = lock(&SESSION);
        if let Some(s) = session.as_mut() {
            if text.as_deref().is_some_and(|t| same_text(t, &s.clipboard_text)) {
                // Written again with the same code (a clipboard manager does that).
                s.clipboard_seq = seq;
                return;
            }
            ended = true;
        }
    }
    if ended {
        disarm("replaced");
    }
    if in_chat {
        CHAT_SEQ.store(seq, Ordering::SeqCst);
        if let Some(text) = text {
            if classify::looks_like_code(&text) {
                arm(text, seq, Source::ChatTab, None, true);
            }
        }
    }
}

/// The window in front is a code editor (whose status bar may say where the cursor is).
fn code_editor_in_front() -> bool {
    let (hwnd, pid, _) = win::foreground();
    pid != std::process::id() && app_for(hwnd, pid).kind == AppKind::CodeEditor
}

/// The editor's page, once it stands still: keys the user just pressed (a Backspace, say) may
/// still be on their way to it, and what a code editor shows is up to 0.2 s behind.
fn settled_page(pid: u32) -> Read {
    let spot = code_editor_in_front();
    let mut read = win::read_page(pid, spot);
    let (step, still) = match read {
        Read::Text { whole: true, .. } => (15, 15),
        Read::Text { .. } => (25, 200),
        _ => return read,
    };
    // Nothing the user did to the text, and all of it where it must be: no need to wait.
    let expected = lock(&SESSION).as_ref().and_then(|s| s.expected_spot());
    if let (Some(want), Read::Text { spot: Some(s), .. }) = (expected, &read) {
        if (s.line, s.col) == want && s.selected == 0 {
            return read;
        }
    }
    let (mut same, mut waited) = (0, 0);
    while same < still && waited < 900 {
        std::thread::sleep(Duration::from_millis(step));
        waited += step;
        let again = win::read_page(pid, spot);
        same = if again == read { same + step } else { 0 };
        read = again;
    }
    read
}

fn target_pid() -> Option<u32> {
    lock(&SESSION).as_ref().and_then(|s| s.target.as_ref().map(|t| t.pid))
}

/// Looks at the page just before the first piece is typed (session.rs, `Session::begin`).
fn begin() {
    let Some(pid) = target_pid() else { return };
    // At once, without waiting for the page to stand still: the first character must not wait.
    // (A status bar that is still a moment behind is worked back from later, `calibrate`.)
    let mut read = win::read_page(pid, code_editor_in_front());
    // VS Code and its relatives build what they tell other programs when first asked: just
    // opened, the status bar may take a moment to say where the cursor is.
    let spotless = |read: &Read| !matches!(read, Read::Text { whole: true, .. } | Read::Text { spot: Some(_), .. });
    if spotless(&read) && code_editor_in_front() && win::may_have_spot() {
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(80));
            read = win::read_page(pid, true);
            if !spotless(&read) {
                break;
            }
        }
    }
    // An editor that gives no text (or none that is known to be its page) and no line and column:
    // a picture of its window shows what stands around the cursor.
    let seen = match read {
        Read::NoText | Read::Text { whole: false, spot: None, .. } => begin_seen(),
        _ => None,
    };
    if let Some(s) = lock(&SESSION).as_mut() {
        s.begin(&read, None);
        if let Some(around) = seen {
            s.begin_seen(around);
        }
        trace(|| format!("  begin {} sight={:?}", shown(&read), s.sight));
    }
}

// ------------------------------------------------------------------ looking at the screen

/// The text cursor as a picture shows it: a thin upright line.
fn as_caret(bar: Bar) -> Caret {
    Caret { x: bar.x as f32, top: bar.top as f32, height: bar.height as f32 }
}

/// Where Windows says the cursor is, made whole from the picture: some programs only tell a
/// point of it (a cursor one pixel high, somewhere in its line), and the row it stands in is
/// known from its true top and height. The thin line drawn at that point is the cursor.
fn told_caret(origin: (i32, i32), shot: &Shot, words: &[Word]) -> Option<Caret> {
    let told = win::caret(origin)?;
    let (min, max) = screen::bar_heights(words).unwrap_or((8, 40));
    if told.height >= min as f32 * 0.6 {
        return Some(told);
    }
    let drawn = shot.bars(min, max).into_iter().find(|bar| {
        (bar.x as f32 - told.x).abs() <= 3.0 && bar.top as f32 <= told.top + told.height + 2.0 && told.top <= (bar.top + bar.height) as f32 + 2.0
    });
    Some(drawn.map_or(told, |bar| Caret { x: told.x, top: bar.top as f32, height: bar.height as f32 }))
}

/// The text cursor found in pictures of the window, for a program that does not say where it
/// is: of all the thin upright lines, the one that blinks (it is in one picture and not in the
/// next), looked for in up to `rounds` pictures. A cursor that does not blink is taken when it is
/// the only such line there is.
fn blinking(hwnd: isize, first: &Shot, words: &[Word], rounds: u32) -> Option<Caret> {
    let (min, max) = screen::bar_heights(words)?;
    let same = |a: &Bar, b: &Bar| a.x.abs_diff(b.x) <= 1 && a.top.abs_diff(b.top) <= 2;
    let mut seen: Vec<(Bar, u32)> = first.bars(min, max).into_iter().map(|b| (b, 1)).collect();
    let mut all = 1u32;
    for round in 1..rounds {
        std::thread::sleep(Duration::from_millis(130));
        let (shot, _) = win::picture(hwnd)?;
        for bar in shot.bars(min, max) {
            match seen.iter_mut().find(|(b, _)| same(b, &bar)) {
                Some(known) => known.1 |= 1 << round,
                None => seen.push((bar, 1 << round)),
            }
        }
        all |= 1 << round;
        let changing: Vec<Bar> = seen.iter().filter(|(_, in_)| *in_ != all).map(|(b, _)| *b).collect();
        if let [one] = changing[..] {
            return Some(as_caret(one));
        }
    }
    match seen[..] {
        [(only, _)] => Some(as_caret(only)),
        _ => None,
    }
}

/// A picture of the editor's window just before typing begins: what stands around the cursor.
/// None: no picture can be taken or read. Some(None): the cursor was not found in it.
fn begin_seen() -> Option<Option<Around>> {
    let (hwnd, ..) = win::foreground();
    let (shot, origin) = win::picture(hwnd)?;
    let words = win::words(&shot)?;
    // Where Windows says the cursor is, or the only thin line there is (no waiting for it to
    // blink: the first character must not wait).
    let single = || screen::bar_heights(&words).map(|(min, max)| shot.bars(min, max)).and_then(|bars| match bars[..] {
        [one] => Some(as_caret(one)),
        _ => None,
    });
    let caret = told_caret(origin, &shot, &words).or_else(single);
    let ink = |l: f32, r: f32, t: f32, b: f32| shot.ink(l, r, t, b);
    let around = screen::begin(&View { words: &words, caret, height: shot.h as f32, ink: &ink });
    trace(|| format!("  begin seen caret={caret:?} words={}", words.len()));
    Some(around)
}

/// Looks at the editor's window (screen.rs) until it stands still: twice the same, or at once
/// when it shows what must be there with nothing done by the user.
fn look_at_screen(ask: &Ask) -> Option<Look> {
    let known = ask.known();
    let expected = |look: &Look| ask.expect.is_some_and(|at| look.seen == Seen::At(Place::On { at, blank: false }));
    let mut before: Option<Look> = None;
    for round in 0..6 {
        if round > 0 {
            std::thread::sleep(Duration::from_millis(60));
        }
        if win::foreground().0 != ask.hwnd {
            return None;
        }
        let (shot, origin) = win::picture(ask.hwnd)?;
        let words = win::words(&shot)?;
        let ink = |l: f32, r: f32, t: f32, b: f32| shot.ink(l, r, t, b);
        let look_with = |caret: Option<Caret>| screen::look(&View { words: &words, caret, height: shot.h as f32, ink: &ink }, &known);
        let told = told_caret(origin, &shot, &words);
        let look = match told {
            Some(_) => look_with(told),
            None => {
                // The only thin line in the picture, where the cursor must be: no need to wait
                // for it to blink.
                let single = screen::bar_heights(&words).map(|(min, max)| shot.bars(min, max)).and_then(|bars| match bars[..] {
                    [one] => Some(look_with(Some(as_caret(one)))),
                    _ => None,
                });
                match single.filter(|look| expected(look)) {
                    Some(look) => look,
                    None => look_with(blinking(ask.hwnd, &shot, &words, 9)),
                }
            }
        };
        trace(|| {
            let dump: Vec<String> = words.iter().map(|w| format!("{:?}@{:.0},{:.0},{:.0},{:.0}", w.text, w.x, w.y, w.w, w.h)).collect();
            format!("  look {round} caret={told:?} -> {:?} cell={:?}\n    words {}", look.seen, look.cell, dump.join(" "))
        });
        if expected(&look) || told.is_none() || before.as_ref().is_some_and(|b| b.seen == look.seen) {
            return Some(look);
        }
        before = Some(look);
    }
    before
}

/// The page as a picture of the window shows it, for an editor that is seen no other way.
fn seen_page(read: &Read) -> Option<Read> {
    let ask = lock(&SESSION).as_ref().filter(|s| s.wants_screen(read)).and_then(|s| s.ask());
    let look = ask.as_ref().and_then(look_at_screen);
    if look.is_none() && matches!(read, Read::NoText) {
        trace(|| format!("  no look: asked={} {}", ask.is_some(), lock(&SESSION).as_ref().map_or(String::new(), |s| s.sight_shown())));
    }
    look.map(Read::Seen)
}

/// A page, for the test log.
fn shown(read: &Read) -> String {
    let Read::Text { page, whole, spot } = read else { return format!("{read:?}") };
    let tail: String = page.before[page.before.len().saturating_sub(40)..].iter().collect();
    let head: String = page.after.iter().take(40).collect();
    format!("[{} {tail:?} | {head:?} {}] whole={whole} spot={spot:?}", page.before.len(), page.after.len())
}

/// Says that the place in the code is not known.
fn say_lost(blind: bool) {
    log(if blind { "place not known: the editor cannot be read" } else { "place not known" });
    let app = lock(&SESSION).as_ref().and_then(|s| s.target.as_ref().map(|t| t.app.clone()));
    emit(notice(if blind { "blind" } else { "lost" }, app));
}

/// Finds the place in the code again from the editor's text (session.rs, `Session::sync`), then
/// types what the keys pressed meanwhile ask for.
fn sync() {
    let Some(pid) = target_pid() else { return };
    let changed = lock(&SESSION).as_ref().is_some_and(|s| s.clipboard_seq != win::clipboard_seq());
    if changed && !still_holds_code() {
        return disarm("replaced");
    }
    let unit = unit();
    // Typing goes on in a window it has not been in. One whose text is read to the letter says
    // how much of the code it already holds (below); in any other, the code begins at its cursor
    // like in the first window.
    if lock(&SESSION).as_ref().is_some_and(|s| s.fresh()) && !matches!(win::read_page(pid, code_editor_in_front()), Read::Text { whole: true, .. }) {
        begin();
        let (keys, from, to) = {
            let mut guard = lock(&SESSION);
            let Some(s) = guard.as_mut() else { return };
            let pending = s.start_fresh();
            s.advance_by(pending, if unit == Unit::All { Unit::Char } else { unit })
        };
        let ok = type_keys(&keys);
        return after_typing(ok, from, to);
    }
    let mut hops = 0;
    let (mut keys, pending, from) = loop {
        // Read outside the lock: the hook must never wait for the editor.
        let read = settled_page(pid);
        let read = seen_page(&read).unwrap_or(read);
        let asks = lock(&SESSION).as_ref().is_some_and(|s| s.asks_after(&read));
        // Whether code is left after the cursor, in an editor seen by line and column: a picture
        // of its window says so, without touching the editor.
        if asks {
            // (In a statement of its own: the session must not be held while the picture is
            // taken, nor when it is taken up again to note what was seen.)
            let ask = lock(&SESSION).as_ref().and_then(|s| s.ask_after(&read));
            if let Some(look) = ask.and_then(|ask| look_at_screen(&ask)) {
                if let Some(s) = lock(&SESSION).as_mut() {
                    s.note_seen(&look);
                }
            }
        }
        let after = None;
        let mut guard = lock(&SESSION);
        let Some(s) = guard.as_mut() else { return };
        if !s.syncing {
            // Paused or cancelled meanwhile.
            return;
        }
        let before = s.pos;
        let found = s.sync(&read, after);
        trace(|| format!("  sync {} after={after:?} pos {before} -> {} {found:?}", shown(&read), s.pos));
        match found {
            Found::Go { first, pending } => {
                // Looking took a while: the next key is not one after a pause.
                s.last_activity = now_ms();
                break (first, pending, before);
            }
            Found::Later => return,
            Found::Lost { blind, news } => {
                drop(guard);
                return if news { say_lost(blind) } else { emit(None) };
            }
            Found::Hop { first } => {
                // Never type with the session held: the hook waits for it, and Windows passes
                // the user's keys on past a hook that waits.
                drop(guard);
                hops += 1;
                if hops > 4 || !type_keys(&first) {
                    let news = lock(&SESSION).as_mut().is_some_and(|s| s.give_up());
                    return if news { say_lost(false) } else { emit(None) };
                }
                // The editor takes a moment to move the cursor all that way.
                std::thread::sleep(Duration::from_millis(120 + first.len() as u64 / 4));
            }
        }
    };
    if unit == Unit::All && pending > 0 {
        if !type_keys(&keys) {
            let to = lock(&SESSION).as_ref().map_or(from, |s| s.pos);
            return after_typing(false, from, to);
        }
        if let Some(s) = lock(&SESSION).as_mut() {
            s.playing = !s.done();
        }
        return burst();
    }
    let to = {
        let mut guard = lock(&SESSION);
        let Some(s) = guard.as_mut() else { return };
        let (rest, _, to) = s.advance_by(pending, unit);
        keys.extend(rest);
        to
    };
    let ok = type_keys(&keys);
    after_typing(ok, from, to);
}

/// Checks whether an editor that is not a plain edit box shows what was typed (session.rs,
/// `Session::calibrate`), while the user types, so it is known before it is needed.
fn calibrate(next: &mut u64) {
    let now = now_ms();
    if now < *next {
        return;
    }
    let wanted = lock(&SESSION).as_ref().and_then(|s| {
        let t = s.target.as_ref()?;
        let ready = s.sight == session::Sight::Unproven && s.pos >= 2 && !s.syncing && !s.playing && !s.paused && !s.needs_sync;
        ready.then_some((t.hwnd, t.pid, s.pos, now >= s.last_activity + session::SYNC_IDLE_MS))
    });
    let Some((hwnd, pid, pos, paused)) = wanted else { return };
    if win::foreground().0 != hwnd {
        return;
    }
    *next = now + 150;
    let read = win::read_page(pid, code_editor_in_front());
    if let Some(s) = lock(&SESSION).as_mut() {
        s.calibrate(&read, paused && s.pos == pos);
        trace(|| format!("  calibrate {} sight={:?}", shown(&read), s.sight));
    }
}

fn expire() {
    let now = now_ms();
    let stale = lock(&SESSION).as_ref().is_some_and(|s| {
        !s.playing && ((s.pos == 0 && now > s.armed_at + UNUSED_MS) || now > s.last_activity + IDLE_MS)
    });
    if stale {
        disarm("expired");
    }
}

/// The hook runs only while code is ready, and a moment longer while a key it took is still held
/// (its release must not reach the program alone).
fn sync_hook(release_by: &mut Option<u64>) {
    let running_out = {
        let mut runout = lock(&RUNOUT);
        if runout.is_some_and(|r| r.over(now_ms())) {
            *runout = None;
        }
        runout.is_some()
    };
    let wanted = (lock(&SESSION).is_some() || running_out) && ENABLED.load(Ordering::Relaxed);
    if wanted {
        *release_by = None;
        if !win::hook_running() && !win::start_hook() {
            log("the keyboard hook could not be started");
            disarm("error");
        }
        return;
    }
    if !win::hook_running() {
        return;
    }
    let held = !lock(&SWALLOWED).is_empty();
    let by = *release_by.get_or_insert(now_ms() + 1500);
    if !held || now_ms() >= by {
        lock(&SWALLOWED).clear();
        *release_by = None;
        win::stop_hook();
    }
}

/// "Type the copied code", pressed in a window: the code goes there (and goes on, if paused).
/// With nothing ready, what was last copied in ZHU becomes ready, code or not: the user said so.
fn type_here(fg: isize, pid: u32) {
    if !ENABLED.load(Ordering::Relaxed) {
        return emit(notice("off", None));
    }
    if pid == std::process::id() || fg == 0 {
        return emit(notice("click_editor", None));
    }
    let app = app_for(fg, pid);
    if app.elevated {
        return emit(notice("elevated", Some(app.name)));
    }
    if lock(&SESSION).is_none() {
        let seq = win::clipboard_seq();
        let ours = seq != 0 && (seq == OWN_SEQ.load(Ordering::SeqCst) || seq == CHAT_SEQ.load(Ordering::SeqCst) || win::test_mode());
        let text = if ours { read_clipboard() } else { None };
        if !text.is_some_and(|t| arm(t, seq, Source::Shortcut, None, false)) {
            return emit(notice("nothing", None));
        }
    }
    if let Some(s) = lock(&SESSION).as_mut() {
        s.bind_here(fg, pid, &app, editor(), now_ms());
    }
    log(&format!("typing goes into {}", app.name));
    emit(notice("here", Some(app.name)));
}

// ------------------------------------------------------------------ from the rest of ZHU

/// Starts the worker. Call once.
pub fn install(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let (tx, rx) = mpsc::channel();
    if TX.set(Mutex::new(tx)).is_ok() {
        std::thread::Builder::new().name("zhu-typing".into()).spawn(move || worker(rx)).ok();
    }
}

/// The "Type the copied code" shortcut. The window in front is noted at once: it is where the
/// user is.
pub fn shortcut_type_here() {
    let (fg, pid, _) = win::foreground();
    send(Cmd::TypeHere { fg, pid });
}

/// The "Cancel typing" shortcut.
pub fn shortcut_cancel() {
    disarm("cancelled");
}

/// Every copy in ZHU's page. `kind`: "code_block" (a code block's Copy button), "selection" (Ctrl+C
/// inside a code block), anything else is text. True when the code is ready to type.
#[tauri::command]
pub fn clipboard_copy(app: AppHandle, text: String, kind: String, language: Option<String>) -> Result<bool, String> {
    let seq = {
        let _writing = lock(&WRITE_LOCK);
        app.clipboard().write_text(text.as_str()).map_err(|e| format!("could not copy: {e}"))?;
        let seq = win::clipboard_seq();
        OWN_SEQ.store(seq, Ordering::SeqCst);
        seq
    };
    let source = match kind.as_str() {
        "code_block" => Some(Source::CodeBlock),
        "selection" => Some(Source::Selection),
        _ => None,
    };
    match source {
        Some(source) if ENABLED.load(Ordering::Relaxed) && arm(text, seq, source, language, true) => Ok(true),
        _ => {
            // Text copied: the code that was ready is no longer what the clipboard holds.
            disarm("replaced");
            Ok(false)
        }
    }
}

/// Settings → Typing copied code.
#[tauri::command]
pub fn typing_configure(enabled: bool, unit: String, editor: String) {
    UNIT.store(
        match Unit::parse(&unit) {
            Unit::Char => 0,
            Unit::Word => 1,
            Unit::Line => 2,
            Unit::All => 3,
        },
        Ordering::Relaxed,
    );
    EDITOR.store(
        match EditorChoice::parse(&editor) {
            EditorChoice::Auto => 0,
            EditorChoice::Plain => 1,
            EditorChoice::Code => 2,
        },
        Ordering::Relaxed,
    );
    let was = ENABLED.swap(enabled, Ordering::SeqCst);
    if was && !enabled {
        disarm("cancelled");
    } else if was != enabled {
        emit(None);
    }
}

#[tauri::command]
pub fn typing_status() -> Status {
    status()
}

/// The ✕ in the title bar.
#[tauri::command]
pub fn typing_cancel() {
    disarm("cancelled");
}

/// ZHU's page got or lost the keyboard (with ZHU in front and the page without it, a chat
/// website in ZHU has it).
#[tauri::command]
pub fn typing_page_focus(focused: bool) {
    PAGE_FOCUSED.store(focused, Ordering::SeqCst);
}
