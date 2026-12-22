//! The decisions, without Windows: what a key press does while code is ready to type.
//! Kept apart so it can be tested (below).

use super::place::{self, Page, Place, Spot};
use super::plan::{self, Key, Nav, Profile, Step, Unit};
use super::screen::{Around, Known, Look, Seen};

/// Where the code came from. Only copies made in ZHU ever get here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The Copy button of a code block in a Custom chat answer.
    CodeBlock,
    /// Ctrl+C on a selection inside such a code block.
    Selection,
    /// A copy inside a chat website in ZHU, judged to be code.
    ChatTab,
    /// The "Type the copied code" shortcut, for whatever was last copied in ZHU.
    Shortcut,
}

impl Source {
    pub fn id(self) -> &'static str {
        match self {
            Source::CodeBlock => "code_block",
            Source::Selection => "selection",
            Source::ChatTab => "chat_tab",
            Source::Shortcut => "shortcut",
        }
    }
}

/// What kind of program a window belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKind {
    /// Notepad, WordPad: no indentation or brackets of their own.
    PlainEditor,
    /// Code editors and IDEs.
    CodeEditor,
    Browser,
    Terminal,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppInfo {
    pub kind: AppKind,
    /// As people know it ("VS Code", "Notepad").
    pub name: String,
    /// Runs as administrator while ZHU does not: Windows would not let ZHU type there.
    pub elevated: bool,
    /// A JetBrains IDE (they take the keys their own way, plan.rs).
    pub jet: bool,
}

/// Programs ZHU knows, by the file name of their program (lower case).
pub fn app_info(exe: &str, elevated: bool) -> AppInfo {
    let exe = exe.to_ascii_lowercase();
    let (kind, name) = match exe.as_str() {
        "notepad.exe" => (AppKind::PlainEditor, "Notepad"),
        "wordpad.exe" | "write.exe" => (AppKind::PlainEditor, "WordPad"),
        "code.exe" => (AppKind::CodeEditor, "VS Code"),
        "code - insiders.exe" => (AppKind::CodeEditor, "VS Code Insiders"),
        "cursor.exe" => (AppKind::CodeEditor, "Cursor"),
        "windsurf.exe" => (AppKind::CodeEditor, "Windsurf"),
        "trae.exe" => (AppKind::CodeEditor, "Trae"),
        "vscodium.exe" | "codium.exe" => (AppKind::CodeEditor, "VSCodium"),
        "positron.exe" => (AppKind::CodeEditor, "Positron"),
        "devenv.exe" => (AppKind::CodeEditor, "Visual Studio"),
        "idea64.exe" | "idea.exe" => (AppKind::CodeEditor, "IntelliJ IDEA"),
        "pycharm64.exe" | "pycharm.exe" => (AppKind::CodeEditor, "PyCharm"),
        "webstorm64.exe" => (AppKind::CodeEditor, "WebStorm"),
        "clion64.exe" => (AppKind::CodeEditor, "CLion"),
        "rider64.exe" => (AppKind::CodeEditor, "Rider"),
        "goland64.exe" => (AppKind::CodeEditor, "GoLand"),
        "phpstorm64.exe" => (AppKind::CodeEditor, "PhpStorm"),
        "rubymine64.exe" => (AppKind::CodeEditor, "RubyMine"),
        "rustrover64.exe" => (AppKind::CodeEditor, "RustRover"),
        "datagrip64.exe" => (AppKind::CodeEditor, "DataGrip"),
        "dataspell64.exe" => (AppKind::CodeEditor, "DataSpell"),
        "studio64.exe" => (AppKind::CodeEditor, "Android Studio"),
        "fleet.exe" => (AppKind::CodeEditor, "Fleet"),
        "sublime_text.exe" => (AppKind::CodeEditor, "Sublime Text"),
        "flowora.exe" => (AppKind::CodeEditor, "FlowOra"),
        "notepad++.exe" => (AppKind::CodeEditor, "Notepad++"),
        "zed.exe" => (AppKind::CodeEditor, "Zed"),
        "eclipse.exe" => (AppKind::CodeEditor, "Eclipse"),
        "netbeans64.exe" | "netbeans.exe" => (AppKind::CodeEditor, "NetBeans"),
        "kate.exe" => (AppKind::CodeEditor, "Kate"),
        "geany.exe" => (AppKind::CodeEditor, "Geany"),
        "notepad2.exe" | "notepad3.exe" => (AppKind::CodeEditor, "Notepad3"),
        "lapce.exe" => (AppKind::CodeEditor, "Lapce"),
        "rstudio.exe" => (AppKind::CodeEditor, "RStudio"),
        "spyder.exe" => (AppKind::CodeEditor, "Spyder"),
        "chrome.exe" => (AppKind::Browser, "Chrome"),
        "msedge.exe" => (AppKind::Browser, "Edge"),
        "firefox.exe" => (AppKind::Browser, "Firefox"),
        "brave.exe" => (AppKind::Browser, "Brave"),
        "opera.exe" | "opera_gx.exe" => (AppKind::Browser, "Opera"),
        "vivaldi.exe" => (AppKind::Browser, "Vivaldi"),
        "arc.exe" => (AppKind::Browser, "Arc"),
        "chromium.exe" => (AppKind::Browser, "Chromium"),
        "windowsterminal.exe" => (AppKind::Terminal, "Terminal"),
        "cmd.exe" | "conhost.exe" | "openconsole.exe" => (AppKind::Terminal, "Command Prompt"),
        "powershell.exe" | "pwsh.exe" => (AppKind::Terminal, "PowerShell"),
        "wezterm-gui.exe" | "alacritty.exe" | "mintty.exe" => (AppKind::Terminal, "Terminal"),
        _ => (AppKind::Other, ""),
    };
    let name = if name.is_empty() {
        let stem = exe.strip_suffix(".exe").unwrap_or(&exe);
        let mut c = stem.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    } else {
        name.to_string()
    };
    let jet = ["idea", "pycharm", "webstorm", "clion", "rider", "goland", "phpstorm", "rubymine", "rustrover", "datagrip", "dataspell", "studio"]
        .iter()
        .any(|ide| exe.strip_suffix(".exe").is_some_and(|stem| stem == *ide || stem.strip_suffix("64") == Some(*ide)));
    AppInfo { kind, name, elevated, jet }
}

/// The "Editor" choice in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorChoice {
    Auto,
    Plain,
    Code,
}

impl EditorChoice {
    pub fn parse(s: &str) -> EditorChoice {
        match s {
            "plain" => EditorChoice::Plain,
            "code" => EditorChoice::Code,
            _ => EditorChoice::Auto,
        }
    }

    pub fn profile(self, app: &AppInfo) -> Profile {
        let code = if app.jet { Profile::Jet } else { Profile::Code };
        match self {
            EditorChoice::Plain => Profile::Plain,
            EditorChoice::Code => code,
            // Code sites in a browser (LeetCode, HackerRank, CodePen) use code editors. A terminal
            // and unknown programs get the text as it is: Escape would clear a terminal's line.
            EditorChoice::Auto => match app.kind {
                AppKind::CodeEditor | AppKind::Browser => code,
                _ => Profile::Plain,
            },
        }
    }
}

/// The window the code goes into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    pub hwnd: isize,
    pub pid: u32,
    pub app: String,
    pub profile: Profile,
}

/// What a key is, for typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyClass {
    /// A key that makes a character in the keyboard layout (letters, digits, signs, Space, Enter,
    /// Tab, the number pad): it starts typing, and types the next piece.
    Char,
    /// A key that makes no character (arrows, Home, End, Insert, Page Up/Down, F-keys):
    /// once typing has begun it types the next piece too, so it can never move the cursor or
    /// delete code in the middle of it.
    Nav,
    /// Types the next piece like the others, except right after the user selected, clicked or
    /// paused: then it deletes, as they mean it to.
    Delete,
    Backspace,
    Escape,
    /// Shift, Ctrl, Alt, the Windows keys, the lock keys, media and volume keys, Print Screen:
    /// always work as usual.
    Modifier,
}

/// `makes_char`: the key makes a character in the layout of the window in front (so the signs of
/// any keyboard count, not only those of an English one).
pub fn key_class(vk: u32, makes_char: bool) -> KeyClass {
    match vk {
        0x08 => KeyClass::Backspace,
        0x1B => KeyClass::Escape,
        0x2E => KeyClass::Delete,
        0x10..=0x12 | 0x14 | 0x2C | 0x5B | 0x5C | 0x90 | 0x91 | 0xA0..=0xB7 => KeyClass::Modifier,
        0x09 | 0x0D | 0x20 => KeyClass::Char,
        0x30..=0x39 | 0x41..=0x5A => KeyClass::Char,
        0x60..=0x6F => KeyClass::Char,
        0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 => KeyClass::Char,
        _ if makes_char => KeyClass::Char,
        _ => KeyClass::Nav,
    }
}

/// Two Esc presses this close together pause typing (one alone types the next piece, like any key).
pub const DOUBLE_ESC_MS: u64 = 500;
/// After the last piece, keys still coming this close together are still the user's typing of the
/// code, and are kept from the editor, however long that goes on.
pub const RUNOUT_GAP_MS: u64 = 1500;
/// After a pause this long everything typed must have arrived in the editor: what it shows then
/// says whether it can be gone by (`Session::calibrate`).
pub const SYNC_IDLE_MS: u64 = 700;

/// What is true when a key is pressed.
pub struct Ctx<'a> {
    /// The window in front (the window that owns it, for a popup or dialog of a program).
    pub fg: isize,
    pub pid: u32,
    pub fg_is_zhu: bool,
    pub app: Option<&'a AppInfo>,
    pub clipboard_seq: u32,
    /// Ctrl, Alt or the Windows key is down: a shortcut, which always works as usual.
    pub chord: bool,
    /// The key itself, and that Ctrl alone is down: some shortcuts change the text.
    pub vk: u32,
    pub ctrl: bool,
    /// A Windows key is down (a shortcut of Windows, not of the editor), or Alt alone.
    pub win: bool,
    pub alt: bool,
    /// The user holds Shift (Shift with an arrow selects: editing, not typing).
    pub shift: bool,
    /// A mouse button was pressed in the window in front since the last key there.
    pub clicked: bool,
    pub unit: Unit,
    pub editor: EditorChoice,
    pub now: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// The key works as usual.
    Pass,
    /// Nobody gets the key, and something changed that the page should show.
    SwallowChanged,
    /// Nobody gets the key (the code is being typed in one go, or the place is being found).
    Swallow,
    /// Nobody gets the key; these keys are typed instead. Steps `from` → `to` (undone if Windows
    /// refuses them). `verify`: the clipboard changed since the code was copied, so first check
    /// that it still holds the code (if not, nothing is typed and typing ends).
    Type { keys: Vec<Key>, from: usize, to: usize, verify: bool },
    /// Nobody gets the key; the rest of the code is typed in one go.
    Burst,
    /// Nobody gets the key; first read the editor's text to find the place in the code
    /// (`Session::sync`), then type what the keys pressed meanwhile ask for.
    Sync,
    /// Nobody gets the key: the user changed the text in an editor ZHU cannot read, so where
    /// typing goes on is not known. Said once.
    Lost,
}

/// The editor's text, as read for `Session::sync`.
#[derive(Clone, Debug, PartialEq)]
pub enum Read {
    /// `whole`: straight from an edit box, all of its text, always right. Otherwise what the
    /// editor tells screen readers, which may be a part, or nothing at all: to be proven. `spot`:
    /// where its status bar says the cursor is, in an editor that has one (then `page` may be
    /// empty).
    Text { page: Page, whole: bool, spot: Option<Spot> },
    /// The editor does not give its text.
    NoText,
    /// It could not be read now (the cursor is in another window, say): nothing is concluded.
    Elsewhere,
    /// The place as a picture of the editor's window shows it (screen.rs), for an editor that
    /// gives neither its text nor the cursor's line and column.
    Seen(Look),
}

/// How ZHU sees where the cursor is in this editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    /// Not known yet: nothing it shows has been seen to follow the typing.
    Unproven,
    /// By its text.
    Text,
    /// By the line and column in its status bar.
    Spot,
    /// By a picture of its window: what any editor shows on the screen.
    Screen,
    /// Not at all: ZHU's own count is all there is.
    None,
}

/// Where the code began in an editor seen by line and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Origin {
    line: usize,
    col: usize,
    /// How wide its tabs are.
    tab: usize,
    /// How many characters stood after the cursor, if that was asked.
    after: Option<usize>,
}

/// What `Session::sync` found.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// Press `first`, then type for `pending` keys.
    Go { first: Vec<Key>, pending: usize },
    /// Press `first` (it takes the cursor behind what stands there), then look again: a picture
    /// does not say to the letter what stands there, so where the cursor lands is looked at
    /// before anything is typed.
    Hop { first: Vec<Key> },
    /// Nothing is typed; the next key looks again.
    Later,
    /// The place is not to be told. `blind`: the editor cannot be read. `news`: it was not so before.
    Lost { blind: bool, news: bool },
}

/// Something is missing in the middle: the code is typed up to `until`, then the cursor goes
/// over the `over` characters that are there already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Gap {
    until: usize,
    over: usize,
}

/// In an editor whose own signs would mix with the rest of a line, what stands after the cursor
/// is taken away and typed again instead; never more than this.
const TAKE_AWAY: usize = 4000;

pub struct Session {
    pub steps: Vec<Step>,
    pub pos: usize,
    pub lines: usize,
    pub chars: usize,
    pub language: Option<String>,
    pub source: Source,
    /// The clipboard's sequence number while it holds this code, and what it holds.
    pub clipboard_seq: u32,
    pub clipboard_text: String,
    pub target: Option<Bound>,
    /// Paused (Esc twice): keys work as usual until "Type the copied code" resumes.
    pub paused: bool,
    /// Being typed in one go (unit "all").
    pub playing: bool,
    pub armed_at: u64,
    pub last_activity: u64,
    /// When Esc was last pressed while typing.
    last_escape: Option<u64>,
    /// The code, and where each step ends in it (in characters).
    code: Vec<char>,
    ends: Vec<usize>,
    /// The place is being found (Decision::Sync); keys meanwhile, to type after.
    pub syncing: bool,
    pending: usize,
    /// The text or the cursor may have changed: look at the page before typing on.
    pub needs_sync: bool,
    /// The user changed the text in a way ZHU cannot follow by counting (a selection deleted, a
    /// shortcut): an editor that cannot be read leaves the place unknown.
    edited: bool,
    /// Ctrl+A just now: what is deleted or typed next takes everything away.
    whole_selected: bool,
    /// A mouse button was pressed since the last piece.
    clicked: bool,
    /// The place is not known: nothing is typed until it is.
    pub lost: bool,
    /// The user pointed at the place ("Type the copied code"): if the page does not say, go on here.
    explicit: bool,
    /// The user put in or changed text ZHU does not know (pasted, undid, typed while paused):
    /// lines and columns no longer say where the code is.
    rewritten: bool,
    /// How this editor is seen: an edit box by its text; others once what they show was seen to
    /// follow the typing (`calibrate`).
    pub sight: Sight,
    origin: Option<Origin>,
    /// Times in a row a pause did not show what it should.
    misses: u8,
    /// The page when typing began, and the furthest place it may hold code up to.
    pub base: Option<Page>,
    reached: usize,
    gap: Option<Gap>,
    /// A picture of this editor's window can be taken and read.
    eyes: bool,
    /// What stood around the cursor in the picture when typing began, and how wide a letter is.
    around: Option<Around>,
    cell: Option<f32>,
    /// The user put the cursor somewhere (a click, a shortcut, a selection) since the place was
    /// last known. Else it is at the end of what is left of the code.
    moved: bool,
    /// A picture of the window showed the code standing up to this place, with nothing of it after
    /// the cursor (for an editor seen by line and column, so nothing has to be selected to count).
    seen_on: Option<usize>,
    /// In a code editor: an empty line of ZHU's own stands under the cursor's line, for the code
    /// to go on in (plan.rs).
    laid: bool,
    /// What the user did since the place was last known may have taken that line away (a
    /// selection downwards, Delete, a shortcut that changes the text).
    below: bool,
    /// Everything is selected and typing begins again: in a code editor the selection is deleted
    /// first (the first key there is Escape, which would only let go of it).
    wipe: bool,
    /// A picture of the window showed lines of the code gone from the first place up to the
    /// second, where the cursor is, with the rest of the code after it (the same editors).
    seen_hole: Option<(usize, usize)>,
    /// ... a piece gone inside the cursor's line, at this place (`Place::Inline`).
    seen_inline: Option<usize>,
    /// ... nothing gone: all of the code from this place on stands after the cursor.
    seen_behind: Option<usize>,
    /// A line is being typed again after a piece was missing inside it (`fill_line`): what
    /// stands under it is looked at as after an edit, when the line is done.
    inline: bool,
    probe: Probe,
    /// The other windows the code was being typed into, each with its own place in it.
    parked: Vec<There>,
    /// Typing went on in a window it had not been in yet: what that window already holds of
    /// the code is looked for before the first piece.
    fresh: bool,
    /// Lines are missing in the middle, in a code editor, and the cursor is at the beginning of
    /// the line that follows them: the line break of the step typing stands at is there already
    /// (only the rest of that step is typed, plan.rs `arrive`).
    arrived: bool,
    /// The first lines of the code are missing, in a code editor, and the cursor is at the
    /// beginning of the line that follows them: an empty line is made above it before the first
    /// piece is typed (plan.rs `open_above`).
    open_above: bool,
}

/// After the user may have taken away the empty line ZHU keeps under the code in a code editor
/// (a selection made with the mouse and deleted, say), it is looked for before one more is made:
/// Right from the end of the code goes onto the line under it, if there is one, and what the
/// editor shows then says whether that line is empty. Then the cursor goes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    None,
    /// Right was pressed at the end of the code, which is at this line and column.
    Stepped(usize, usize),
    /// The cursor came to the line under it, and End was pressed there.
    Ended(usize),
}

/// Where typing stands in one window: all that is true of that window alone.
#[derive(Clone)]
struct There {
    target: Bound,
    pos: usize,
    reached: usize,
    gap: Option<Gap>,
    base: Option<Page>,
    lost: bool,
    edited: bool,
    rewritten: bool,
    laid: bool,
    origin: Option<Origin>,
    misses: u8,
    sight: Sight,
    eyes: bool,
    around: Option<Around>,
    cell: Option<f32>,
}

/// What ZHU knows when it looks at a picture of the editor (screen.rs, `Known`), and the window.
pub struct Ask {
    pub hwnd: isize,
    pub code: Vec<char>,
    pub reached: usize,
    pub edited: bool,
    pub moved: bool,
    pub expect: Option<usize>,
    pub base: Option<Around>,
    pub cell: Option<f32>,
    pub spot: Option<usize>,
}

impl Ask {
    pub fn known(&self) -> Known<'_> {
        Known { code: &self.code, reached: self.reached, edited: self.edited, moved: self.moved, expect: self.expect, base: self.base.as_ref(), cell: self.cell, spot: self.spot }
    }
}

/// Shortcuts (with Ctrl) that take text away: Backspace, Delete, K, X.
fn takes_text(vk: u32) -> bool {
    matches!(vk, 0x08 | 0x2E | 0x4B | 0x58)
}

/// Shortcuts (with Ctrl) that put text in or bring it back: Enter, D, V, Y, Z.
fn puts_text(vk: u32) -> bool {
    matches!(vk, 0x0D | 0x44 | 0x56 | 0x59 | 0x5A)
}

impl Session {
    pub fn new(code: &str, clipboard_text: String, clipboard_seq: u32, source: Source, language: Option<String>, now: u64) -> Session {
        let steps = plan::steps(code);
        let mut ends = Vec::with_capacity(steps.len());
        let mut at = 0;
        for step in &steps {
            at += match step {
                Step::Char { .. } => 1,
                Step::Newline { indent, .. } => 1 + indent.chars().count(),
            };
            ends.push(at);
        }
        Session {
            steps,
            pos: 0,
            lines: code.split('\n').count(),
            chars: code.chars().count(),
            language,
            source,
            clipboard_seq,
            clipboard_text,
            target: None,
            paused: false,
            playing: false,
            armed_at: now,
            last_activity: now,
            last_escape: None,
            code: code.chars().collect(),
            ends,
            syncing: false,
            pending: 0,
            needs_sync: false,
            edited: false,
            whole_selected: false,
            clicked: false,
            lost: false,
            explicit: false,
            rewritten: false,
            sight: Sight::Unproven,
            origin: None,
            misses: 0,
            base: None,
            reached: 0,
            gap: None,
            eyes: false,
            around: None,
            cell: None,
            moved: false,
            seen_on: None,
            laid: false,
            below: false,
            wipe: false,
            seen_hole: None,
            seen_inline: None,
            seen_behind: None,
            inline: false,
            probe: Probe::None,
            parked: Vec::new(),
            fresh: false,
            arrived: false,
            open_above: false,
        }
    }

    pub fn done(&self) -> bool {
        self.pos >= self.steps.len()
    }

    /// Ready, typing, paused or lost, as the page shows it.
    pub fn state(&self) -> &'static str {
        if self.paused {
            "paused"
        } else if self.lost {
            "lost"
        } else if self.pos > 0 || self.playing {
            "typing"
        } else {
            "armed"
        }
    }

    pub fn profile(&self) -> Profile {
        self.target.as_ref().map(|t| t.profile).unwrap_or(Profile::Plain)
    }

    /// Where in the code (in characters) the step `pos` starts.
    fn offset(&self, pos: usize) -> usize {
        if pos == 0 { 0 } else { self.ends[pos - 1] }
    }

    /// The code goes into this window. Every window keeps its own place in the code: one that
    /// was left for another is taken up again as it was (and looked at first, the user may have
    /// changed it meanwhile); in a new one typing begins anew. True for a new window while
    /// typing was under way in another.
    fn bind(&mut self, hwnd: isize, pid: u32, app: &AppInfo, editor: EditorChoice) -> bool {
        let bound = Bound { hwnd, pid, app: app.name.clone(), profile: editor.profile(app) };
        if !self.target.as_ref().is_some_and(|t| t.hwnd != hwnd) {
            self.target = Some(bound);
            return false;
        }
        let left = self.park();
        let begun = left.is_some();
        if let Some(there) = left {
            self.parked.retain(|t| t.target.hwnd != there.target.hwnd);
            self.parked.push(there);
        }
        self.whole_selected = false;
        self.wipe = false;
        self.seen_on = None;
        self.below = false;
        match self.parked.iter().position(|t| t.target.hwnd == hwnd) {
            Some(i) => {
                let there = self.parked.swap_remove(i);
                self.unpark(there);
                self.target = Some(bound);
                self.needs_sync = true;
                self.moved = true;
                self.clicked = false;
                false
            }
            None => {
                // It holds none of the code as far as ZHU knows, and whether it can be read is
                // not known.
                self.target = Some(bound);
                self.start_over();
                self.sight = Sight::Unproven;
                self.eyes = false;
                self.around = None;
                self.cell = None;
                begun
            }
        }
    }

    /// The place in the window typing is in, to be taken up again later (None: nothing typed there).
    fn park(&self) -> Option<There> {
        let target = self.target.clone()?;
        (self.pos > 0 || self.lost).then(|| There {
            target,
            pos: self.pos,
            reached: self.reached,
            gap: self.gap,
            base: self.base.clone(),
            lost: self.lost,
            edited: self.edited,
            rewritten: self.rewritten,
            laid: self.laid,
            origin: self.origin,
            misses: self.misses,
            sight: self.sight,
            eyes: self.eyes,
            around: self.around.clone(),
            cell: self.cell,
        })
    }

    fn unpark(&mut self, there: There) {
        self.target = Some(there.target);
        self.pos = there.pos;
        self.reached = there.reached;
        self.gap = there.gap;
        self.base = there.base;
        self.lost = there.lost;
        self.edited = there.edited;
        self.rewritten = there.rewritten;
        self.laid = there.laid;
        self.origin = there.origin;
        self.misses = there.misses;
        self.sight = there.sight;
        self.eyes = there.eyes;
        self.around = there.around;
        self.cell = there.cell;
    }

    /// Typing is about to begin in a window it has not been in: what the window holds is looked
    /// at first (`Decision::Sync`).
    pub fn fresh(&self) -> bool {
        self.fresh && self.pos == 0
    }

    /// Nothing of that window can be read to the letter: typing begins at its cursor. Returns
    /// how many keys were pressed meanwhile.
    pub fn start_fresh(&mut self) -> usize {
        self.fresh = false;
        self.needs_sync = false;
        self.explicit = false;
        self.syncing = false;
        self.clicked = false;
        self.moved = false;
        std::mem::take(&mut self.pending)
    }

    /// The user asked for the code to go into this window ("Type the copied code", or resume).
    pub fn bind_here(&mut self, hwnd: isize, pid: u32, app: &AppInfo, editor: EditorChoice, now: u64) {
        let fresh = self.bind(hwnd, pid, app, editor);
        self.fresh = fresh;
        self.paused = false;
        self.last_escape = None;
        // The user may have edited while paused: look first. They chose the place, though: if the
        // page does not say more, typing goes on at the cursor.
        self.needs_sync = self.pos > 0 || fresh;
        if self.sight == Sight::None {
            self.edited = false;
        }
        self.whole_selected = false;
        self.lost = false;
        // (With nothing typed yet there is no place to find: the first piece goes to the cursor.)
        self.explicit = self.pos > 0 || fresh;
        self.last_activity = now;
    }

    /// Everything typed is gone: typing begins again.
    fn start_over(&mut self) {
        self.pos = 0;
        self.reached = 0;
        self.gap = None;
        self.base = None;
        self.lost = false;
        self.edited = false;
        self.needs_sync = false;
        self.whole_selected = false;
        self.clicked = false;
        self.moved = false;
        self.rewritten = false;
        self.laid = false;
        self.below = false;
        self.arrived = false;
        self.probe = Probe::None;
        self.origin = None;
        self.misses = 0;
        if self.sight == Sight::None {
            // It may only not have shown anything yet.
            self.sight = Sight::Unproven;
        }
    }

    pub fn on_key(&mut self, key: KeyClass, ctx: &Ctx) -> Decision {
        let here = self.target.as_ref().is_some_and(|t| t.hwnd == ctx.fg);
        let started = self.pos > 0 || self.playing || self.lost;
        if here && started && ctx.clicked {
            self.clicked = true;
            self.moved = true;
            self.needs_sync = true;
            self.whole_selected = false;
        }
        if ctx.chord {
            // A shortcut works as usual. In the editor while typing it may change the text or
            // move the cursor, and then the next key looks first. Saving, copying, switching
            // windows and the shortcuts of Windows itself do neither.
            let harmless = ctx.win || (ctx.alt && ctx.vk == 0x09) || (ctx.ctrl && matches!(ctx.vk, 0x53 | 0x43 | 0x2D));
            if here && started && key != KeyClass::Modifier && !harmless {
                self.needs_sync = true;
                let deletes = matches!(ctx.vk, 0x08 | 0x2E | 0x58);
                if ctx.ctrl && ctx.vk == 0x41 {
                    self.whole_selected = true;
                } else if self.whole_selected && deletes {
                    self.start_over();
                } else if takes_text(ctx.vk) || puts_text(ctx.vk) {
                    self.whole_selected = false;
                    self.edited = true;
                    self.rewritten |= puts_text(ctx.vk);
                    self.moved |= puts_text(ctx.vk);
                    self.below |= ctx.vk != 0x08;
                } else {
                    // Ctrl+Home, Ctrl+F and the like may put the cursor anywhere.
                    self.moved = true;
                }
            }
            return Decision::Pass;
        }
        if key == KeyClass::Modifier || ctx.fg_is_zhu {
            return Decision::Pass;
        }
        if self.done() {
            // The last piece is on its way; what the user still presses goes nowhere.
            return if here { Decision::Swallow } else { Decision::Pass };
        }
        if !here {
            // A code editor or Notepad takes the code by itself, at a key that makes a
            // character: when nothing is typed yet, and also when typing is under way in another
            // window (the code then goes on in this one, each window keeping its own place in
            // it). A browser, a terminal or another program only through the shortcut, so typing
            // a message there never turns into code.
            let auto = ctx.app.filter(|a| matches!(a.kind, AppKind::CodeEditor | AppKind::PlainEditor) && !a.elevated);
            let Some(app) = auto else { return Decision::Pass };
            if self.paused || key != KeyClass::Char {
                return Decision::Pass;
            }
            if self.bind(ctx.fg, ctx.pid, app, ctx.editor) {
                // A window typing has not been in: what it already holds of the code is looked
                // for; with none of it, the code begins at its cursor.
                self.fresh = true;
                self.needs_sync = true;
                self.explicit = true;
            }
            self.clicked |= ctx.clicked && self.pos > 0;
        }
        if self.paused {
            self.edited = true;
            self.moved = true;
            self.below = true;
            self.rewritten |= key == KeyClass::Char;
            return Decision::Pass;
        }
        let readable = self.sight == Sight::Text;
        let editing = self.clicked || self.edited || self.lost || (readable && self.needs_sync);
        match key {
            // Before the first piece, only a key that makes a character starts typing: moving
            // around the editor with the arrows (or closing something with Esc) stays possible.
            KeyClass::Nav | KeyClass::Escape | KeyClass::Backspace | KeyClass::Delete if !started => Decision::Pass,
            KeyClass::Backspace | KeyClass::Delete | KeyClass::Nav if self.playing => Decision::Swallow,
            KeyClass::Backspace | KeyClass::Delete if self.whole_selected => {
                // Everything is deleted, whether the editor can be read or not.
                self.start_over();
                Decision::Pass
            }
            // Shift with an arrow (or Home, End…) selects: that is editing, and works as usual. So
            // do the arrows when the user has to find the way back, or leaves a selection.
            KeyClass::Nav if ctx.shift || self.lost || self.whole_selected => {
                self.needs_sync = true;
                self.edited |= ctx.shift || self.whole_selected;
                self.moved = true;
                // Page Down, End, Right, Down: the selection may go past the end of the code.
                self.below |= ctx.shift && matches!(ctx.vk, 0x22 | 0x23 | 0x27 | 0x28);
                self.whole_selected = false;
                Decision::Pass
            }
            KeyClass::Escape if self.lost || self.last_escape.is_some_and(|t| ctx.now <= t + DOUBLE_ESC_MS) => {
                self.paused = true;
                self.playing = false;
                self.syncing = false;
                self.pending = 0;
                self.last_escape = None;
                Decision::SwallowChanged
            }
            KeyClass::Backspace if self.syncing => {
                self.pending = self.pending.saturating_sub(1);
                Decision::Swallow
            }
            // The editor deletes as it always does (a selection too), and the next key looks at
            // what is left: always in an editor that can be read, and in any other when the user
            // is editing (there the place is then unknown).
            KeyClass::Backspace if readable || editing => self.user_deletes(ctx.now),
            KeyClass::Delete if !self.syncing && editing => {
                self.below = true;
                self.user_deletes(ctx.now)
            }
            KeyClass::Backspace => {
                self.last_activity = ctx.now;
                let from = self.pos;
                self.pos -= 1;
                self.reached = self.offset(self.pos);
                let mut keys = Vec::new();
                plan::backward(&self.steps[self.pos], self.pos == 0, self.profile(), &mut self.laid, &mut keys);
                Decision::Type { keys, from, to: self.pos, verify: false }
            }
            _ => {
                if key == KeyClass::Escape {
                    self.last_escape = Some(ctx.now);
                }
                if self.playing {
                    return Decision::Swallow;
                }
                if self.syncing {
                    self.pending += 1;
                    return Decision::Swallow;
                }
                self.last_activity = ctx.now;
                if self.whole_selected {
                    // What is typed now takes the place of everything.
                    self.start_over();
                    self.wipe = true;
                }
                // ZHU goes by its own record of the keys: every key that reaches the editor
                // comes past it, so nothing changes there that it does not know of, however long
                // the user pauses. It looks at the editor only after what the keys cannot tell:
                // a click, a selection, a shortcut that changes the text.
                if self.needs_sync && self.sight != Sight::None {
                    self.syncing = true;
                    self.pending = 1;
                    return Decision::Sync;
                }
                if self.edited || self.lost {
                    // Not to be read, and changed in a way that cannot be counted: no guessing.
                    return if std::mem::replace(&mut self.lost, true) { Decision::Swallow } else { Decision::Lost };
                }
                self.needs_sync = false;
                self.clicked = false;
                let verify = ctx.clipboard_seq != self.clipboard_seq;
                if ctx.unit == Unit::All && !verify {
                    self.playing = true;
                    return Decision::Burst;
                }
                let (keys, from, to) = self.advance_by(1, if ctx.unit == Unit::All { Unit::Char } else { ctx.unit });
                Decision::Type { keys, from, to, verify }
            }
        }
    }

    fn user_deletes(&mut self, now: u64) -> Decision {
        self.last_activity = now;
        self.needs_sync = true;
        self.edited = true;
        Decision::Pass
    }

    /// The page just before the first piece is typed. `after`: how many characters stand after the
    /// cursor, where only that can be asked.
    pub fn begin(&mut self, read: &Read, after: Option<usize>) {
        match read {
            Read::Text { page, whole, spot } => {
                self.base = Some(page.clone());
                self.origin = spot.map(|s| Origin { line: s.line, col: s.col, tab: 4, after });
                if *whole {
                    self.sight = Sight::Text;
                }
            }
            Read::NoText => self.sight = Sight::None,
            Read::Elsewhere | Read::Seen(_) => {}
        }
    }

    /// A picture of the editor's window was taken and read just before the first piece is typed:
    /// what stood around the cursor (None: the cursor was not found in it).
    pub fn begin_seen(&mut self, around: Option<Around>) {
        self.eyes = true;
        self.around = around;
        if self.sight == Sight::None {
            self.sight = Sight::Screen;
        }
    }

    /// With no text and no line and column to go by: by the picture, if there is one.
    fn unread(&self) -> Sight {
        if self.eyes { Sight::Screen } else { Sight::None }
    }

    /// The place is to be found in a picture of the window: the editor gives no text (or none
    /// that shows the code), and no line and column.
    pub fn wants_screen(&self, read: &Read) -> bool {
        if !self.eyes {
            return false;
        }
        match read {
            // (Also in an editor whose text was gone by until now: it is not given any more, once
            // it was seen not to be the page as it stands.)
            Read::NoText => true,
            // Seen by its picture so far: that stays (whatever else the editor shows was never
            // seen to follow the typing).
            Read::Text { whole: false, .. } if self.sight == Sight::Screen => true,
            // A page told in part and without a line and column (a page in a program made from
            // a browser) is gone by only where it puts the cursor in the code, and not where it
            // tells the code without its empty lines (it is then not the page as it stands).
            // Also after it was gone by before: such a page can stop telling the truth.
            Read::Text { page, whole: false, spot: None } if self.sight != Sight::Spot => {
                let empty_line = |text: &[char]| text.windows(2).any(|w| w == ['\n', '\n']);
                let squeezed = empty_line(&self.code[..self.reached.min(self.code.len())]) && page.before.len() + page.after.len() > 0 && !empty_line(&page.before) && !empty_line(&page.after);
                let place = place::find(page, self.base.as_ref(), &self.code, self.offset(self.pos), self.reached, false);
                squeezed || !matches!(place, Place::On { at, .. } | Place::Behind { at, .. } | Place::Missing { at, .. } if at > 0)
            }
            _ => false,
        }
    }

    /// How the editor is seen, for the test log.
    pub fn sight_shown(&self) -> String {
        format!("sight={:?} eyes={}", self.sight, self.eyes)
    }

    pub fn ask(&self) -> Option<Ask> {
        let target = self.target.as_ref()?;
        let quiet = !self.needs_sync && !self.edited && !self.clicked && !self.lost;
        Some(Ask {
            hwnd: target.hwnd,
            code: self.code.clone(),
            reached: self.reached,
            edited: self.edited,
            moved: self.moved,
            expect: quiet.then(|| self.offset(self.pos)),
            base: self.around.clone(),
            cell: self.cell,
            spot: None,
        })
    }

    /// The same for an editor seen by line and column, whose picture is only asked what stands
    /// after the cursor (`asks_after`): with the place its line and column give.
    pub fn ask_after(&self, read: &Read) -> Option<Ask> {
        let (Some(o), Read::Text { spot: Some(s), .. }) = (self.origin, read) else { return self.ask() };
        let spot = place::place_at(&self.code, (s.line, s.col), (o.line, o.col), o.tab);
        self.ask().map(|ask| Ask { spot, ..ask })
    }

    /// Checks whether what an editor shows follows the typing (its text, or the line and column):
    /// only then is it gone by. An edit box always is. `sure`: the user paused, so everything
    /// typed must be there by now.
    pub fn calibrate(&mut self, read: &Read, sure: bool) {
        if self.sight != Sight::Unproven || self.needs_sync || self.pos == 0 {
            return;
        }
        let typed = self.offset(self.pos);
        match read {
            Read::Text { whole: true, .. } => self.sight = Sight::Text,
            Read::Text { page, spot, .. } => {
                let base = self.base.clone().unwrap_or_default();
                // An editor that says the cursor's line and column is gone by those, also when it
                // tells some text as well (VS Code, once it takes a screen reader to be there,
                // tells the lines around the cursor, and not always as they stand that moment).
                if spot.is_some_and(|s| self.spot_follows(s, typed, sure)) {
                    self.sight = Sight::Spot;
                } else if spot.is_none() && place::shows_typing(page, &base, &self.code, typed) {
                    self.sight = Sight::Text;
                } else if sure {
                    self.misses += 1;
                    if spot.is_none() || self.misses >= 3 {
                        self.sight = self.unread();
                    }
                }
            }
            Read::NoText => self.sight = self.unread(),
            Read::Elsewhere | Read::Seen(_) => {}
        }
    }

    /// The line and column are where a place typed just now is (the status bar is a little behind).
    fn spot_follows(&mut self, spot: Spot, typed: usize, sure: bool) -> bool {
        let here = (spot.line, spot.col);
        if let Some(o) = self.origin {
            for tab in [o.tab, 4, 2, 8, 3, 1] {
                let start = (o.line, o.col);
                if here != start && place::place_at(&self.code[..typed], here, start, tab).is_some_and(|at| at > 0 && at + 80 >= typed) {
                    self.origin = Some(Origin { tab, ..o });
                    return true;
                }
            }
        }
        if sure && spot.selected == 0 {
            // It had not caught up when typing began: worked back from where the cursor is now,
            // and to be seen to follow from there.
            let code = &self.code[..typed];
            let lines = code.iter().filter(|c| **c == '\n').count();
            let (o, after) = (self.origin, self.origin.and_then(|o| o.after));
            let col = if lines == 0 { spot.col.saturating_sub(typed) } else { o.map_or(1, |o| o.col) };
            if col > 0 && spot.line > lines {
                self.origin = Some(Origin { line: spot.line - lines, col, tab: 4, after });
            }
        }
        false
    }

    /// Where the status bar must say the cursor is when nothing was touched since the last piece
    /// (after a click or a deletion it may still show the old place, so then it says nothing).
    pub fn expected_spot(&self) -> Option<(usize, usize)> {
        // (Not while the empty line under the code is looked for: the cursor was sent away then.)
        let o = self.origin.filter(|_| self.sight == Sight::Spot && !self.edited && !self.clicked && self.probe == Probe::None)?;
        Some(place::spot_of(&self.code, self.offset(self.pos), (o.line, o.col), o.tab))
    }

    /// What was deleted could be the end of the code or something in the middle: whether more
    /// stands after the cursor has to be found out (a picture of the window shows it).
    pub fn asks_after(&self, read: &Read) -> bool {
        let (Sight::Spot, true, Some(o), Read::Text { spot: Some(s), .. }) = (self.sight, self.edited && !self.rewritten, self.origin, read) else {
            return false;
        };
        place::place_at(&self.code, (s.line, s.col), (o.line, o.col), o.tab).is_some_and(|at| at < self.reached)
    }

    /// What a picture of the window shows, for an editor seen by line and column that has to
    /// know whether code is left after the cursor (`asks_after`). True: it is not, so nothing
    /// has to be selected in the editor to count it.
    pub fn note_seen(&mut self, look: &Look) -> bool {
        self.cell = look.cell.or(self.cell);
        self.seen_on = match look.seen {
            Seen::At(Place::On { at, blank: false }) => Some(at),
            _ => None,
        };
        // Whole lines gone above the cursor's line, which begins the rest of the code.
        self.seen_hole = match look.seen {
            Seen::At(Place::Missing { at, until, .. }) => Some((at, until)),
            _ => None,
        };
        self.seen_inline = match look.seen {
            Seen::At(Place::Inline { at }) => Some(at),
            _ => None,
        };
        self.seen_behind = match look.seen {
            Seen::At(Place::Behind { at, over }) if at == self.reached => Some(at - over),
            _ => None,
        };
        self.seen_on.is_some()
    }

    /// Finds the place in the code from the page as it is now (place.rs). `after`: how many
    /// characters stand after the cursor, when that was asked (`asks_after`).
    pub fn sync(&mut self, read: &Read, after: Option<usize>) -> Found {
        self.syncing = false;
        // The empty line under the code is only counted on when the user cannot have taken it
        // away (if it is still there after all, one more is laid: an empty line too many).
        let doubt = std::mem::take(&mut self.below) || self.rewritten || (self.edited && self.clicked);
        if doubt {
            self.laid = false;
        }
        // (Where the text cannot be read to the letter, that line is then looked for, below.)
        let wanted = doubt && self.profile() != Profile::Plain;
        let pending = std::mem::take(&mut self.pending);
        let seen_on = self.seen_on.take();
        let seen_hole = self.seen_hole.take();
        let (seen_inline, seen_behind) = (self.seen_inline.take(), self.seen_behind.take());
        let trusted = self.sight == Sight::Text;
        let fresh = std::mem::take(&mut self.fresh);
        if let Read::Seen(look) = read {
            return self.sync_seen(look, pending, wanted);
        }
        if let (Sight::Spot, Read::Text { spot: Some(spot), .. }) = (self.sight, read) {
            return self.sync_spot(*spot, after, (seen_on, seen_hole, seen_inline, seen_behind), pending, wanted);
        }
        let (page, whole, spot) = match read {
            Read::Text { page, whole, spot } => (page, *whole, *spot),
            Read::NoText if self.sight == Sight::Unproven => return self.blind(pending, true),
            // Not now (or not any more, for a moment): look again at the next key.
            _ if self.sight != Sight::Unproven || self.edited => {
                self.needs_sync = true;
                return Found::Later;
            }
            _ => return Found::Go { first: Vec::new(), pending },
        };
        let typed = self.offset(self.pos);
        let mut place = place::find(page, self.base.as_ref(), &self.code, typed, self.reached, whole);
        // In a code editor the cursor may stand behind the end of the code with nothing missing:
        // on the empty line ZHU keeps under it (a click below the text), behind closers the
        // editor put. The page is then read as from the end of the code.
        let mut moved = page.clone();
        let mut shown = page;
        if self.profile() != Profile::Plain && self.reached > 0 && page.before.last() == Some(&'\n') {
            for back in 1..=9 {
                let Some(c) = moved.before.pop() else { break };
                moved.after.insert(0, c);
                if place::find(&moved, self.base.as_ref(), &self.code, typed, self.reached, whole) == (Place::On { at: self.reached, blank: false }) {
                    place = Place::Past { at: self.reached, back, under: true };
                    shown = &moved;
                    break;
                }
                if !moved.before.last().is_some_and(|c| ")]}>\"'`".contains(*c)) {
                    break;
                }
            }
        }
        let page = shown;
        if !trusted && !whole {
            // Never seen to show what was typed. A place in the code is proof; an empty page is
            // not (some editors show one always).
            let proof = match place {
                Place::On { at, .. } | Place::Behind { at, .. } | Place::Missing { at, .. } | Place::Past { at, .. } | Place::Inline { at } => at > 0,
                Place::Lost => false,
            };
            // (With a line and column told as well, those are waited for: `calibrate`.)
            if !proof || spot.is_some() {
                return self.blind(pending, spot.is_none());
            }
        }
        self.sight = Sight::Text;
        if place == Place::Lost && !whole && !self.edited {
            // A browser tells its page without the empty lines: if all of the code still stands
            // there, the user only moved the cursor. It goes to about the end of the code, and
            // where it lands is looked at before anything is typed.
            if let Some(over) = place::find_moved(page, self.base.as_ref(), &self.code, self.reached) {
                self.needs_sync = true;
                self.moved = true;
                self.syncing = true;
                self.pending = pending;
                return Found::Hop { first: vec![Key::Tap(Nav::Right); over] };
            }
        }
        if let Some(rest) = self.base.as_ref().filter(|_| whole).and_then(|b| page.after.strip_suffix(&b.after[..])) {
            // The page says it: what stands after the cursor ends with a line break of ZHU's.
            self.laid = rest.last() == Some(&'\n');
        }
        if fresh && whole && self.base.is_none() {
            // A window typing has not been in: what stands before the code there is its page.
            let own = match place {
                Place::On { at, .. } => at.min(self.code.len()),
                _ => 0,
            };
            let keep = page.before.len().saturating_sub(own);
            if page.before[keep..] == self.code[..own] {
                self.base = Some(Page { before: page.before[..keep].to_vec(), after: page.after.clone() });
            }
        }
        let explicit = std::mem::take(&mut self.explicit);
        if place == Place::Lost {
            self.laid = false;
        }
        if place == Place::Lost && !explicit {
            self.needs_sync = true;
            return Found::Lost { blind: false, news: !std::mem::replace(&mut self.lost, true) };
        }
        self.found();
        let typed_on = Found::Go { first: self.go(place, page), pending };
        if self.lost { Found::Lost { blind: false, news: true } } else { typed_on }
    }

    /// The same from a picture of the editor's window (screen.rs).
    fn sync_seen(&mut self, look: &Look, pending: usize, wanted: bool) -> Found {
        let explicit = std::mem::take(&mut self.explicit);
        let probing = std::mem::replace(&mut self.probe, Probe::None) != Probe::None;
        self.cell = look.cell.or(self.cell);
        match look.seen {
            Seen::At(place) => {
                self.sight = Sight::Screen;
                if matches!(place, Place::On { at: 0, .. }) {
                    // From the beginning: this is the page typing begins on.
                    self.around = look.around.clone().or(self.around.take());
                }
                self.found();
                if let (Place::Inline { at }, true) = (place, self.profile() != Profile::Plain) {
                    // A piece is gone inside the cursor's line: the rest of the line is taken
                    // away and the line typed again; what is under it is looked at after.
                    let mut first = self.fill_line(at);
                    if wanted && self.gap.is_none() && self.breaks_ahead() {
                        // (The last line typed: is the empty line still under it? `Probe`.)
                        self.probe = Probe::Stepped(0, 0);
                        first.push(Key::Tap(Nav::Right));
                        self.hop(pending);
                        return Found::Hop { first };
                    }
                    return Found::Go { first, pending };
                }
                if let (Place::Missing { at, until, over, .. }, true) = (place, self.profile() != Profile::Plain) {
                    // Whole lines are gone above the cursor's line: they are put in again above
                    // it, and then the page is looked at once more.
                    if self.fill(at, until, over) {
                        return Found::Go { first: Vec::new(), pending };
                    }
                    self.needs_sync = true;
                    return Found::Lost { blind: false, news: !std::mem::replace(&mut self.lost, true) };
                }
                if probing && matches!(place, Place::Past { under: true, .. }) {
                    // Right went onto an empty line under the code: the one to go on in.
                    self.laid = true;
                }
                let first = self.go(place, &Page::default());
                if matches!(place, Place::Behind { .. } | Place::Past { .. }) {
                    self.hop(pending);
                    return Found::Hop { first };
                }
                if wanted && first.is_empty() && !self.lost && matches!(place, Place::On { blank: false, .. }) && self.breaks_ahead() {
                    // Is the empty line still under the code? Right, and a look.
                    self.probe = Probe::Stepped(0, 0);
                    self.hop(pending);
                    return Found::Hop { first: vec![Key::Tap(Nav::Right)] };
                }
                Found::Go { first, pending }
            }
            Seen::Unsure(_) if probing => {
                // Right went into other text: back, and looked at again.
                self.hop(pending);
                Found::Hop { first: vec![Key::Tap(Nav::Left)] }
            }
            Seen::Unsure(_) if explicit => {
                // The user pointed here: the code goes on at the cursor.
                self.laid = false;
                self.reached = self.offset(self.pos);
                self.found();
                Found::Go { first: Vec::new(), pending }
            }
            Seen::Unsure(_) => {
                self.needs_sync = true;
                Found::Lost { blind: false, news: !std::mem::replace(&mut self.lost, true) }
            }
        }
    }

    /// Keys are pressed that move the cursor, and where it lands is looked at before anything is
    /// typed (`Found::Hop`).
    fn hop(&mut self, pending: usize) {
        self.needs_sync = true;
        self.moved = true;
        self.syncing = true;
        self.pending = pending;
    }

    /// A line break of the code is still to come from where typing stands.
    fn breaks_ahead(&self) -> bool {
        self.steps[self.pos.min(self.steps.len())..].iter().any(|step| matches!(step, Step::Newline { .. }))
    }

    /// The cursor did not come to rest where the code stands (`Found::Hop`, twice): no guessing.
    pub fn give_up(&mut self) -> bool {
        self.syncing = false;
        self.pending = 0;
        self.needs_sync = true;
        !std::mem::replace(&mut self.lost, true)
    }

    /// The same by line and column. They prove nothing about the text, so they count only as long
    /// as the user took text away, and put none in.
    #[allow(clippy::type_complexity)]
    fn sync_spot(&mut self, spot: Spot, after: Option<usize>, seen: (Option<usize>, Option<(usize, usize)>, Option<usize>, Option<usize>), pending: usize, wanted: bool) -> Found {
        let (seen_on, seen_hole, seen_inline, seen_behind) = seen;
        let explicit = std::mem::take(&mut self.explicit);
        let Some(o) = self.origin else { return self.blind(pending, true) };
        // Looking for the empty line under the code (`Probe`).
        match std::mem::replace(&mut self.probe, Probe::None) {
            // Right came to the beginning of a line under the code: is it empty? End says.
            Probe::Stepped(line, _) if spot.selected == 0 && (spot.line, spot.col) == (line + 1, 1) => {
                self.found();
                self.probe = Probe::Ended(line);
                self.hop(pending);
                return Found::Hop { first: vec![Key::Tap(Nav::End)] };
            }
            // Still at its beginning: empty, the line to go on in. Either way, back up.
            Probe::Ended(line) if spot.selected == 0 && spot.line == line + 1 => {
                self.found();
                self.laid = spot.col == 1;
                self.hop(pending);
                return Found::Hop { first: vec![Key::Tap(Nav::Left); spot.col] };
            }
            // (Right did not leave the line: the end of the page, or a closer after the code.)
            _ => {}
        }
        // Behind the end of the code with nothing missing: at the beginning of the line under
        // it (the empty line ZHU keeps there in a code editor, where a click below the text puts
        // the cursor), or further right on its last line (behind closers the editor put there).
        let end = place::spot_of(&self.code, self.reached, (o.line, o.col), o.tab);
        let here = (spot.line, spot.col);
        if self.profile() != Profile::Plain && self.reached > 0 && !self.rewritten && !self.edited && spot.selected == 0 {
            if here == (end.0 + 1, 1) {
                // Where Left lands is looked at before anything is typed.
                self.found();
                self.needs_sync = true;
                self.moved = true;
                self.syncing = true;
                self.pending = pending;
                return Found::Hop { first: vec![Key::Tap(Nav::Left)] };
            }
            if here.0 == end.0 && here.1 > end.1 && here.1 - end.1 <= 200 {
                self.found();
                let mut first = vec![Key::Tap(Nav::Left); here.1 - end.1];
                first.extend(self.go_to(self.reached, false));
                return Found::Go { first, pending };
            }
        }
        let at = place::place_at(&self.code, (spot.line, spot.col), (o.line, o.col), o.tab).filter(|at| *at <= self.reached && !self.rewritten);
        if let (Some(at), Some((from, until)), true, true) = (at, seen_hole, self.edited, self.profile() != Profile::Plain) {
            // Whole lines are gone here, and the rest of the code stands after the cursor: they
            // are put in again above it, and then the place is looked at once more.
            if from == at && until <= self.reached {
                self.found();
                if self.fill(at, until, self.reached - until) {
                    return Found::Go { first: Vec::new(), pending };
                }
                self.needs_sync = true;
                return Found::Lost { blind: false, news: !std::mem::replace(&mut self.lost, true) };
            }
        }
        if let (Some(at), true, true) = (at, self.edited, self.profile() != Profile::Plain) {
            // A piece is gone inside the cursor's line (the picture says so): the rest of the
            // line is taken away and the line typed again.
            if seen_inline == Some(at) && at < self.reached {
                self.found();
                let mut first = self.fill_line(at);
                if wanted && self.gap.is_none() && self.breaks_ahead() {
                    // (The last line typed: is the empty line still under it? `Probe`.)
                    self.probe = Probe::Stepped(spot.line, spot.col);
                    first.push(Key::Tap(Nav::Right));
                    self.hop(pending);
                    return Found::Hop { first };
                }
                return Found::Go { first, pending };
            }
        }
        let first = match at {
            Some(at) if at == self.reached => Some(self.go_to(at, false)),
            // Something was taken away, but not here: the picture shows all of the code from
            // the cursor on.
            Some(at) if self.edited && seen_behind == Some(at) => {
                let mut first = vec![Key::Tap(Nav::Right); self.reached - at];
                first.extend(self.go_to(self.reached, false));
                Some(first)
            }
            // Only moved: everything typed still stands after the cursor.
            Some(at) if !self.edited => {
                let mut first = vec![Key::Tap(Nav::Right); self.reached - at];
                first.extend(self.go_to(self.reached, false));
                Some(first)
            }
            // Something was deleted, here: what is left of the code after it is typed again.
            Some(at) => (if seen_on == Some(at) { Some(0) } else { after.zip(o.after).and_then(|(now, then)| now.checked_sub(then)) }).filter(|rest| *rest <= (self.reached - at + 16).min(TAKE_AWAY)).map(|rest| {
                let mut first = vec![Key::ShiftTap(Nav::Right); rest];
                if rest > 0 {
                    first.push(Key::Tap(Nav::Delete));
                }
                self.reached = at;
                first.extend(self.go_to(at, false));
                first
            }),
            None => None,
        };
        match first {
            Some(mut first) => {
                self.found();
                if wanted && self.breaks_ahead() {
                    // Is the empty line still under the code? Right from its end, and a look.
                    let end = place::spot_of(&self.code, self.reached, (o.line, o.col), o.tab);
                    self.probe = Probe::Stepped(end.0, end.1);
                    first.push(Key::Tap(Nav::Right));
                    self.hop(pending);
                    return Found::Hop { first };
                }
                Found::Go { first, pending }
            }
            None if explicit => {
                // The user pointed here: the code goes on at the cursor, and begins to count anew.
                let typed = self.offset(self.pos);
                let lines = self.code[..typed].iter().filter(|c| **c == '\n').count();
                self.laid = false;
                self.reached = typed;
                self.origin = (spot.line > lines).then_some(Origin { line: spot.line - lines, after: None, ..o });
                self.sight = Sight::Unproven;
                self.found();
                Found::Go { first: Vec::new(), pending }
            }
            None => {
                self.needs_sync = true;
                Found::Lost { blind: false, news: !std::mem::replace(&mut self.lost, true) }
            }
        }
    }

    /// What to press first to go on at this place.
    fn go(&mut self, place: Place, page: &Page) -> Vec<Key> {
        match place {
            Place::On { at, blank } => {
                if at == 0 {
                    // From the beginning: this is the page typing begins on.
                    let mut base = page.clone();
                    // The empty line ZHU keeps under the code is not part of the user's page.
                    let own = base.after.len().saturating_sub(self.base.as_ref().map_or(base.after.len(), |b| b.after.len()));
                    if self.laid && own > 0 && base.after[own - 1] == '\n' {
                        base.after.remove(own - 1);
                    }
                    if blank {
                        let line = base.before.iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
                        base.before.truncate(line);
                    }
                    self.base = Some(base);
                }
                self.reached = at;
                self.go_to(at, blank)
            }
            Place::Behind { at, over } => {
                let mut first = vec![Key::Tap(Nav::Right); over];
                first.extend(self.go_to(at, false));
                first
            }
            Place::Inline { at } => self.fill_line(at),
            Place::Past { at, back, .. } => {
                let mut first = vec![Key::Tap(Nav::Left); back];
                first.extend(self.go_to(at, false));
                first
            }
            Place::Missing { at, until, over, blank } => {
                if self.profile() == Profile::Plain {
                    self.gap = Some(Gap { until, over });
                    self.go_to(at, blank)
                } else if over <= TAKE_AWAY {
                    // A code editor indents and closes brackets by itself, which would mix with
                    // what stands there: that is taken away (it is the code, letter for letter)
                    // and typed again.
                    let mut first = vec![Key::ShiftTap(Nav::Right); over];
                    first.push(Key::Tap(Nav::Delete));
                    self.reached = at;
                    first.extend(self.go_to(at, blank));
                    first
                } else {
                    self.needs_sync = true;
                    self.lost = true;
                    Vec::new()
                }
            }
            // The user pointed here.
            Place::Lost => Vec::new(),
        }
    }

    /// In a code editor, lines of the code from `at` up to `until` are gone and the cursor is at
    /// the beginning of the line that follows them: typing goes on with them, above that line.
    /// False when the two places are not beginnings of lines.
    fn fill(&mut self, at: usize, until: usize, over: usize) -> bool {
        let breaks_before = |s: &Session, place: usize| {
            let p = s.ends.partition_point(|&end| end < place);
            (p < s.steps.len() && matches!(s.steps[p], Step::Newline { .. }) && s.offset(p) + 1 == place).then_some(p)
        };
        let from = if at == 0 { Some(0) } else { breaks_before(self, at) };
        let (Some(from), Some(last)) = (from, breaks_before(self, until)) else { return false };
        if from > last || at >= until {
            return false;
        }
        self.pos = from;
        self.arrived = at > 0;
        // From the code's beginning there is no line break to arrive by: the first line is given
        // an empty line of its own above the one that follows, before anything is typed.
        self.open_above = at == 0;
        self.laid = false;
        self.gap = Some(Gap { until, over });
        true
    }

    /// In a code editor a piece is gone at `at`, inside its line, with the rest of the line (or
    /// of another line that was joined to it) after the cursor: that rest is taken away and the
    /// line typed again from here. Where the code went on under it, Right then goes there and
    /// the page is looked at again (lines may be gone there too). Returns what to press first.
    fn fill_line(&mut self, at: usize) -> Vec<Key> {
        let mut first = Vec::new();
        plan::clear_after(self.profile(), &mut first);
        let end = self.code[at..].iter().position(|c| *c == '\n').map(|i| at + i).filter(|end| *end < self.reached);
        if end.is_none() {
            // The last line typed: the code goes on from here, as after its end was deleted.
            self.reached = at;
        }
        first.extend(self.go_to(at, false));
        if let Some(end) = end {
            self.gap = Some(Gap { until: end + 1, over: self.reached - (end + 1) });
            self.laid = true;
            self.inline = true;
        }
        first
    }

    fn found(&mut self) {
        self.inline = false;
        self.arrived = false;
        self.open_above = false;
        self.needs_sync = false;
        self.edited = false;
        self.rewritten = false;
        self.clicked = false;
        self.moved = false;
        self.lost = false;
        self.gap = None;
    }

    /// The editor's text cannot be gone by: ZHU's own count goes on, unless the user changed the
    /// text in a way it cannot follow. `for_good`: it will not show anything later either.
    fn blind(&mut self, pending: usize, for_good: bool) -> Found {
        if for_good {
            self.sight = self.unread();
        }
        if std::mem::take(&mut self.explicit) {
            self.edited = false;
            self.lost = false;
            self.laid = false;
        }
        if self.edited || self.lost {
            return Found::Lost { blind: true, news: !std::mem::replace(&mut self.lost, true) };
        }
        self.needs_sync = false;
        self.clicked = false;
        Found::Go { first: Vec::new(), pending }
    }

    /// Typing goes on at this place of the code; returns what to press first (the rest of a
    /// line's indentation; for `blank`, the cursor's line is selected to be replaced).
    fn go_to(&mut self, at: usize, blank: bool) -> Vec<Key> {
        let mut first = Vec::new();
        if blank {
            first.push(Key::ShiftTap(Nav::Home));
        }
        let mut p = self.ends.partition_point(|&end| end <= at);
        let start = self.offset(p);
        if start < at {
            // In a line break's indentation.
            if let Step::Newline { indent, .. } = &self.steps[p] {
                first.extend(indent.chars().skip(at - start - 1).map(Key::Text));
            }
            p += 1;
        }
        self.pos = p;
        self.reached = self.reached.max(self.offset(p));
        first
    }

    /// Types `n` key presses' worth from where typing is: (keys, from, to).
    pub fn advance_by(&mut self, n: usize, unit: Unit) -> (Vec<Key>, usize, usize) {
        let from = self.pos;
        let profile = self.profile();
        let mut keys = Vec::new();
        if std::mem::take(&mut self.wipe) && profile != Profile::Plain && n > 0 {
            // (Delete: in a JetBrains IDE the key behind a Backspace is sometimes lost, plan.rs.)
            keys.push(Key::Tap(Nav::Delete));
        }
        for _ in 0..n {
            if std::mem::take(&mut self.arrived) && profile != Profile::Plain && self.pos < self.steps.len() {
                // The line break is there: an empty line is made above the line that follows,
                // and its indentation typed.
                plan::arrive_over(&self.steps[self.pos], profile, &mut self.laid, true, &mut keys);
                self.pos += 1;
                continue;
            }
            let goal = plan::advance(&self.steps, self.pos, unit);
            let Some(gap) = self.gap else {
                keys.extend(plan::forward_range(&self.steps, self.pos, goal, profile, &mut self.laid));
                self.pos = goal;
                continue;
            };
            if profile != Profile::Plain {
                // The missing lines end with a line break, and what follows stands in the line
                // under the one being typed: Right goes there, and the page is looked at again.
                let last = self.ends.partition_point(|&end| end < gap.until);
                let end = goal.min(last).max(self.pos);
                if std::mem::take(&mut self.open_above) && plan::open_above(profile, &mut keys) {
                    self.laid = true;
                }
                keys.extend(plan::forward_range_over(&self.steps, self.pos, end, profile, &mut self.laid, true));
                self.pos = end;
                if end < last {
                    continue;
                }
                plan::leave(&self.steps[last], profile, &mut self.laid, &mut keys);
                self.pos = last + 1;
                self.laid = true;
                self.gap = None;
                self.needs_sync = true;
                self.moved = true;
                // After a line typed again: what is under it may have lines missing too.
                self.edited |= std::mem::take(&mut self.inline);
                break;
            }
            let end = goal.min(self.ends.partition_point(|&end| end <= gap.until));
            keys.extend(plan::forward_range(&self.steps, self.pos, end, profile, &mut self.laid));
            self.pos = end;
            let at = self.offset(end);
            if end == goal && at < gap.until {
                continue;
            }
            // The hole ends here, perhaps within a line break's indentation (the rest is there).
            if at < gap.until {
                if let Step::Newline { indent, .. } = &self.steps[end] {
                    keys.push(Key::Tap(Nav::Enter));
                    keys.extend(indent.chars().take(gap.until - at - 1).map(Key::Text));
                }
            }
            // Over what stands there already; the next key looks where that is.
            keys.extend(std::iter::repeat_n(Key::Tap(Nav::Right), gap.over));
            self.pos = self.ends.partition_point(|&e| e <= gap.until + gap.over);
            self.gap = None;
            self.needs_sync = true;
            break;
        }
        self.reached = self.reached.max(self.offset(self.pos));
        (keys, from, self.pos)
    }
}

/// After the last piece of the code: the user is usually still typing for a moment. Those keys
/// are still the typing of the code and must not reach the editor; once the user stops for a
/// moment (or uses a shortcut, or goes to another window), keys work as usual again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Runout {
    pub hwnd: isize,
    pub last: u64,
}

impl Runout {
    pub fn new(hwnd: isize, now: u64) -> Runout {
        Runout { hwnd, last: now }
    }

    pub fn over(&self, now: u64) -> bool {
        now > self.last + RUNOUT_GAP_MS
    }

    /// Some(true): keep the key from the editor; Some(false): let it through and go on; None: over.
    pub fn on_key(&mut self, key: KeyClass, fg: isize, chord: bool, now: u64) -> Option<bool> {
        if fg != self.hwnd || chord || self.over(now) {
            return None;
        }
        if key == KeyClass::Modifier {
            return Some(false);
        }
        self.last = now;
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeahead::plan::Nav;

    fn editor() -> AppInfo {
        app_info("Code.exe", false)
    }

    fn ctx<'a>(fg: isize, app: Option<&'a AppInfo>) -> Ctx<'a> {
        Ctx { fg, pid: 1, fg_is_zhu: false, app, clipboard_seq: 7, chord: false, vk: 0x41, ctrl: false, win: false, alt: false, shift: false, clicked: false, unit: Unit::Char, editor: EditorChoice::Auto, now: 0 }
    }

    fn at<'a>(fg: isize, app: Option<&'a AppInfo>, now: u64) -> Ctx<'a> {
        Ctx { now, ..ctx(fg, app) }
    }

    fn session(code: &str) -> Session {
        Session::new(code, code.to_string(), 7, Source::CodeBlock, None, 0)
    }

    fn typed(ch: char, from: usize) -> Decision {
        Decision::Type { keys: vec![Key::Text(ch)], from, to: from + 1, verify: false }
    }

    #[test]
    fn a_code_editor_takes_the_code_by_itself_and_each_key_types_one_character() {
        let app = editor();
        let mut s = session("ab");
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), typed('a', 0));
        assert_eq!(s.target.as_ref().unwrap().profile, Profile::Code);
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), typed('b', 1));
        assert!(s.done());
        // What is still pressed while the last piece is on its way goes nowhere.
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), Decision::Swallow);
    }

    #[test]
    fn once_typing_any_key_types_the_code_and_none_gets_through() {
        let app = editor();
        let mut s = session("abcd");
        s.sight = Sight::None;
        // Before the start, the arrows and Esc are the editor's.
        assert_eq!(s.on_key(KeyClass::Nav, &ctx(1, Some(&app))), Decision::Pass);
        assert_eq!(s.on_key(KeyClass::Escape, &ctx(1, Some(&app))), Decision::Pass);
        assert!(s.target.is_none());
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), typed('a', 0));
        // Then an arrow, Delete or an F-key types the next piece instead of moving the cursor.
        assert_eq!(s.on_key(KeyClass::Nav, &ctx(1, Some(&app))), typed('b', 1));
        // One Esc too (a stray press while typing).
        assert_eq!(s.on_key(KeyClass::Escape, &at(1, Some(&app), 1000)), typed('c', 2));
        // Shift and the like are left alone.
        assert_eq!(s.on_key(KeyClass::Modifier, &ctx(1, Some(&app))), Decision::Pass);
        assert_eq!(s.pos, 3);
    }

    #[test]
    fn esc_twice_pauses_until_resumed() {
        let app = editor();
        let mut s = session("abcd");
        s.sight = Sight::None;
        s.on_key(KeyClass::Char, &ctx(1, Some(&app)));
        assert_eq!(s.on_key(KeyClass::Escape, &at(1, Some(&app), 1000)), typed('b', 1));
        assert_eq!(s.on_key(KeyClass::Escape, &at(1, Some(&app), 1300)), Decision::SwallowChanged);
        assert_eq!(s.state(), "paused");
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), Decision::Pass);
        s.bind_here(1, 1, &app, EditorChoice::Auto, 0);
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), typed('c', 2));
        // Two Esc far apart are two pieces.
        assert_eq!(s.on_key(KeyClass::Escape, &at(1, Some(&app), 5000)), typed('d', 3));
    }

    #[test]
    fn a_browser_or_unknown_program_needs_the_shortcut() {
        for exe in ["chrome.exe", "slack.exe", "WindowsTerminal.exe"] {
            let app = app_info(exe, false);
            let mut s = session("ab");
            assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), Decision::Pass, "{exe}");
            s.bind_here(1, 1, &app, EditorChoice::Auto, 0);
            assert!(matches!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), Decision::Type { .. }), "{exe}");
        }
    }

    #[test]
    fn shortcuts_and_zhu_itself_are_left_alone() {
        let app = editor();
        let mut s = session("ab");
        let mut c = ctx(1, Some(&app));
        c.chord = true;
        assert_eq!(s.on_key(KeyClass::Char, &c), Decision::Pass);
        let mut c = ctx(1, Some(&app));
        c.fg_is_zhu = true;
        assert_eq!(s.on_key(KeyClass::Char, &c), Decision::Pass);
        assert_eq!(s.pos, 0);
    }

    #[test]
    fn typing_stays_with_its_window() {
        let app = editor();
        let mut s = session("abc");
        s.sight = Sight::None;
        s.on_key(KeyClass::Char, &ctx(1, Some(&app)));
        // A browser, or a program ZHU does not know: its keys are its own.
        let other = app_info("chrome.exe", false);
        assert_eq!(s.on_key(KeyClass::Char, &ctx(2, Some(&other))), Decision::Pass);
        // Back: typing goes on where it stopped.
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), typed('b', 1));
    }

    #[test]
    fn each_window_keeps_its_own_place_in_the_code() {
        let app = editor();
        let mut s = session("abcd");
        s.sight = Sight::None;
        s.on_key(KeyClass::Char, &ctx(1, Some(&app)));
        s.on_key(KeyClass::Char, &ctx(1, Some(&app)));
        // Another editor, with none of the code: it is looked at, and gets the code from the
        // beginning (here nothing of it can be read).
        assert_eq!(s.on_key(KeyClass::Char, &ctx(2, Some(&app))), Decision::Sync);
        assert!(s.fresh());
        assert_eq!(s.start_fresh(), 1);
        assert_eq!(s.advance_by(1, Unit::Char), (vec![Key::Text('a')], 0, 1));
        // Arrows and Backspace in the window that was left are its own.
        assert_eq!(s.on_key(KeyClass::Backspace, &ctx(1, Some(&app))), Decision::Pass);
        // A character there: the code goes on where that window stood.
        s.sight = Sight::None;
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), typed('c', 2));
        // And in the second window, where that one stood.
        assert_eq!(s.on_key(KeyClass::Char, &ctx(2, Some(&app))), typed('b', 1));
    }

    #[test]
    fn a_window_that_already_holds_some_of_the_code_gets_the_rest() {
        let np = app_info("notepad.exe", false);
        let mut d = Desk::new(edit_box);
        d.mash(30);
        // Notepad++ in another window, where the first lines stand already, after a note.
        let second = CODE.find(" = 2").unwrap();
        let npp = app_info("notepad++.exe", false);
        assert_eq!(d.s.on_key(KeyClass::Char, &Ctx { now: 5000, ..ctx(2, Some(&npp)) }), Decision::Sync);
        let page = Page::new(&format!("// note\n{}", &CODE[..second]), "");
        let found = d.s.sync(&Read::Text { page, whole: true, spot: None }, None);
        assert!(matches!(found, Found::Go { pending: 1, .. }), "{found:?}");
        assert_eq!((d.s.offset(d.s.pos), d.s.profile()), (second, Profile::Code));
        assert_eq!(d.s.base, Some(Page::new("// note\n", "")));
        // An empty one gets all of it.
        let wordpad = app_info("wordpad.exe", false);
        assert_eq!(d.s.on_key(KeyClass::Char, &Ctx { now: 6000, ..ctx(3, Some(&wordpad)) }), Decision::Sync);
        let found = d.s.sync(&Read::Text { page: Page::new("", ""), whole: true, spot: None }, None);
        assert!(matches!(found, Found::Go { pending: 1, .. }), "{found:?}");
        assert_eq!(d.s.pos, 0);
        // Back in Notepad: where it stood there.
        d.s.on_key(KeyClass::Char, &Ctx { now: 7000, ..ctx(1, Some(&np)) });
        assert_eq!(d.s.pos, 30);
    }

    #[test]
    fn backspace_takes_back_one_step() {
        let app = editor();
        let mut s = session("ab");
        s.on_key(KeyClass::Char, &ctx(1, Some(&app)));
        assert_eq!(s.on_key(KeyClass::Backspace, &ctx(1, Some(&app))), Decision::Type { keys: vec![Key::Tap(Nav::Backspace)], from: 1, to: 0, verify: false });
        // Nothing typed any more: Backspace is the editor's own.
        assert_eq!(s.on_key(KeyClass::Backspace, &ctx(1, Some(&app))), Decision::Pass);
    }

    #[test]
    fn a_changed_clipboard_is_checked_but_the_key_never_gets_through() {
        let app = editor();
        let mut s = session("ab");
        let mut c = ctx(1, Some(&app));
        c.clipboard_seq = 8;
        assert_eq!(s.on_key(KeyClass::Char, &c), Decision::Type { keys: vec![Key::Text('a')], from: 0, to: 1, verify: true });
    }

    #[test]
    fn all_at_once() {
        let app = editor();
        let mut s = session("ab");
        let mut c = ctx(1, Some(&app));
        c.unit = Unit::All;
        assert_eq!(s.on_key(KeyClass::Char, &c), Decision::Burst);
        assert_eq!(s.on_key(KeyClass::Char, &c), Decision::Swallow);
        assert_eq!(s.on_key(KeyClass::Nav, &c), Decision::Swallow);
        assert_eq!(s.on_key(KeyClass::Escape, &at(1, Some(&app), 100)), Decision::Swallow);
        assert_eq!(s.on_key(KeyClass::Escape, &at(1, Some(&app), 200)), Decision::SwallowChanged);
        assert!(!s.playing);
    }

    #[test]
    fn an_administrator_window_is_never_taken_by_itself() {
        let app = app_info("code.exe", true);
        let mut s = session("ab");
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), Decision::Pass);
    }

    #[test]
    fn after_the_end_keys_are_kept_until_the_user_stops() {
        let mut r = Runout::new(1, 0);
        assert_eq!(r.on_key(KeyClass::Char, 1, false, 400), Some(true));
        assert_eq!(r.on_key(KeyClass::Nav, 1, false, 1500), Some(true));
        assert_eq!(r.on_key(KeyClass::Backspace, 1, false, 2900), Some(true));
        assert_eq!(r.on_key(KeyClass::Modifier, 1, false, 3000), Some(false));
        // A pause: over.
        assert_eq!(r.on_key(KeyClass::Char, 1, false, 3000 + RUNOUT_GAP_MS + 1), None);
        // A shortcut or another window ends it at once.
        let mut r = Runout::new(1, 0);
        assert_eq!(r.on_key(KeyClass::Char, 1, true, 10), None);
        let mut r = Runout::new(1, 0);
        assert_eq!(r.on_key(KeyClass::Char, 2, false, 10), None);
        // However long the user keeps typing.
        let mut r = Runout::new(1, 0);
        for t in (1000..120_000).step_by(1000) {
            assert_eq!(r.on_key(KeyClass::Char, 1, false, t), Some(true));
        }
    }

    fn text(keys: &[Key]) -> String {
        keys.iter().map(|k| match k { Key::Text(c) => c.to_string(), Key::Tap(n) => format!("<{n:?}>"), Key::ShiftTap(n) => format!("<S-{n:?}>") }).collect()
    }

    /// An editor with a user at it: keys go through the session as they would for real, and the
    /// page changes as the editor would change it.
    struct Desk {
        s: Session,
        app: AppInfo,
        now: u64,
        before: String,
        after: String,
        /// Its text can be read (`whole`), or is only shown to screen readers, or not at all.
        read: fn(&Desk) -> Read,
        chord: u32,
        clicked: bool,
        selected: bool,
        /// It gives nothing, but a picture of its window can be taken (screen.rs).
        eyes: bool,
    }

    const CODE: &str = "fn main() {\n    let a = 1;\n    let b = 2;\n    show(a + b);\n}";

    fn edit_box(d: &Desk) -> Read {
        Read::Text { page: Page::new(&d.before, &d.after), whole: true, spot: None }
    }
    fn screen_reader(d: &Desk) -> Read {
        Read::Text { page: Page::new(&d.before, &d.after), whole: false, spot: None }
    }
    fn shows_nothing(_: &Desk) -> Read {
        Read::Text { page: Page::default(), whole: false, spot: None }
    }
    /// As VS Code is: no text, but the line and column.
    fn status_bar(d: &Desk) -> Read {
        let line = d.before.matches('\n').count() + 1;
        let col = d.before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        let page = Page::new("", "The editor is not accessible at this time.");
        Read::Text { page, whole: false, spot: Some(Spot { line, col, selected: 0 }) }
    }
    fn unreadable(_: &Desk) -> Read {
        Read::NoText
    }

    impl Desk {
        fn new(read: fn(&Desk) -> Read) -> Desk {
            Desk { s: session(CODE), app: app_info("notepad.exe", false), now: 0, before: String::new(), after: String::new(), read, chord: 0, clicked: false, selected: false, eyes: false }
        }

        /// An editor that is only seen in a picture of its window.
        fn seen() -> Desk {
            Desk { eyes: true, ..Desk::new(unreadable) }
        }

        fn picture(&self) -> crate::typeahead::screen::fake::Screen {
            crate::typeahead::screen::fake::Screen::new(&self.before, &self.after)
        }

        fn after_count(&self) -> Option<usize> {
            matches!((self.read)(self), Read::Text { spot: Some(_), .. }).then(|| self.after.chars().count())
        }

        fn press(&mut self, keys: &[Key]) {
            let mut marked = 0;
            for k in keys {
                match k {
                    Key::Text(c) => self.insert(*c),
                    Key::Tap(Nav::Enter) => self.insert('\n'),
                    Key::Tap(Nav::Backspace) => self.backspace(),
                    Key::Tap(Nav::Right) => {
                        let c = self.after.remove(0);
                        self.before.push(c);
                    }
                    Key::ShiftTap(Nav::Home) => {
                        let line = self.before.rfind('\n').map_or(0, |i| i + 1);
                        self.before.truncate(line);
                    }
                    Key::ShiftTap(Nav::Right) => marked += 1,
                    Key::Tap(Nav::Delete) => {
                        self.after.drain(..std::mem::take(&mut marked));
                    }
                    other => panic!("not pressed in Notepad: {other:?}"),
                }
            }
        }

        fn insert(&mut self, c: char) {
            if std::mem::take(&mut self.selected) {
                self.before.clear();
                self.after.clear();
            }
            self.before.push(c);
        }

        fn backspace(&mut self) {
            if std::mem::take(&mut self.selected) {
                self.before.clear();
                self.after.clear();
            } else {
                self.before.pop();
            }
        }

        fn key(&mut self, key: KeyClass) -> Decision {
            self.now += 50;
            let app = self.app.clone();
            let c = Ctx { now: self.now, chord: self.chord != 0, ctrl: self.chord != 0, vk: self.chord, clicked: std::mem::take(&mut self.clicked), ..ctx(1, Some(&app)) };
            let decision = self.s.on_key(key, &c);
            match &decision {
                Decision::Type { keys, from, to, .. } => {
                    if *from == 0 && *to > 0 {
                        let read = (self.read)(self);
                        let after = self.after_count();
                        self.s.begin(&read, after);
                        if self.eyes {
                            self.s.begin_seen(Some(self.picture().around()));
                        }
                    }
                    self.press(keys);
                }
                Decision::Sync => {
                    for _ in 0..4 {
                        let mut read = (self.read)(self);
                        if self.eyes && self.s.wants_screen(&read) {
                            let ask = self.s.ask().expect("typing into a window");
                            read = Read::Seen(self.picture().look(&ask.known(), true));
                        }
                        let after = if self.s.asks_after(&read) { self.after_count() } else { None };
                        match self.s.sync(&read, after) {
                            Found::Go { first, pending } => {
                                self.press(&first);
                                let (keys, ..) = self.s.advance_by(pending, Unit::Char);
                                self.press(&keys);
                                break;
                            }
                            // The cursor goes behind what stands there, and the page is looked at again.
                            Found::Hop { first } => self.press(&first),
                            _ => break,
                        }
                    }
                }
                Decision::Pass if key == KeyClass::Backspace && self.chord == 0 => self.backspace(),
                _ => {}
            }
            let read = (self.read)(self);
            self.s.calibrate(&read, false);
            decision
        }

        fn mash(&mut self, n: usize) -> &mut Desk {
            for _ in 0..n {
                if self.s.done() {
                    break;
                }
                self.key(KeyClass::Char);
            }
            self
        }

        fn shortcut(&mut self, vk: u32) {
            self.chord = vk;
            self.key(if vk == 0x08 { KeyClass::Backspace } else { KeyClass::Char });
            self.chord = 0;
        }

        fn page(&self) -> String {
            format!("{}|{}", self.before, self.after)
        }

        /// The user changes the page with the mouse: cursor and deletions as given.
        fn by_mouse(&mut self, before: &str, after: &str) {
            (self.before, self.after) = (before.into(), after.into());
            self.clicked = true;
        }
    }

    #[test]
    fn everything_deleted_at_once_begins_again_in_any_editor() {
        // Also with no pause at all before it, and in editors that cannot be read.
        for read in [edit_box, screen_reader, status_bar, shows_nothing, unreadable] {
            for typed in [1, 5, 40] {
                let mut d = Desk::new(read);
                d.mash(typed);
                d.shortcut(0x41); // Ctrl+A
                d.selected = true;
                assert_eq!(d.key(KeyClass::Backspace), Decision::Pass);
                assert_eq!(d.page(), "|");
                d.mash(500);
                assert_eq!(d.before, CODE);
            }
        }
    }

    #[test]
    fn everything_replaced_by_typing_over_it() {
        for read in [edit_box, screen_reader, status_bar, shows_nothing, unreadable] {
            let mut d = Desk::new(read);
            d.mash(30);
            d.shortcut(0x41);
            d.selected = true;
            d.mash(500);
            assert_eq!(d.before, CODE);
        }
    }

    #[test]
    fn deleted_bit_by_bit_to_nothing_or_to_anywhere() {
        for (read, eyes) in [(edit_box as fn(&Desk) -> Read, false), (screen_reader, false), (status_bar, false), (shows_nothing, false), (unreadable, false), (unreadable, true)] {
            for (typed, deleted) in [(30, 10), (30, 30), (30, 60), (45, 1), (12, 12)] {
                let mut d = Desk { eyes, ..Desk::new(read) };
                d.mash(typed);
                for _ in 0..deleted {
                    d.key(KeyClass::Backspace);
                }
                d.mash(500);
                assert_eq!(d.before, CODE, "{typed} typed, {deleted} deleted");
            }
        }
    }

    #[test]
    fn the_mouse_anywhere_in_a_readable_editor() {
        let typed = &CODE[..CODE.find("show").unwrap()];
        let second = typed.find("    let a").unwrap();
        let third = typed.find("    let b").unwrap();
        for read in [edit_box, screen_reader, status_bar] {
            let pages = [
                ("", ""),                                       // all of it deleted
                (&typed[..second], ""),                         // the end deleted
                (&typed[..second], &typed[third..]),            // a line in the middle deleted
                (&typed[..second + 6], &typed[third + 8..]),    // a piece across lines deleted
                (&typed[..second + 3], &typed[second + 3..]),   // only clicked into the middle
                ("", typed),                                    // clicked at the very beginning
            ];
            for (before, after) in pages {
                let mut d = Desk::new(read);
                while d.before != typed {
                    d.mash(1);
                }
                // With the mouse: select, then Backspace (or only a click, when nothing is gone).
                if before.len() + after.len() < typed.len() {
                    (d.before, d.after) = (format!("{before}#"), after.to_string());
                    d.clicked = true;
                    assert_eq!(d.key(KeyClass::Backspace), Decision::Pass);
                } else {
                    d.by_mouse(before, after);
                }
                assert_eq!(d.page(), format!("{before}|{after}"));
                d.mash(500);
                assert_eq!(d.page(), format!("{CODE}|"), "from {before:?} | {after:?}");
            }
        }
    }

    #[test]
    fn an_editor_seen_only_in_a_picture_of_its_window() {
        let typed = &CODE[..CODE.find("show").unwrap()];
        let second = typed.find("    let a").unwrap();
        let third = typed.find("    let b").unwrap();
        let ready = || {
            let mut d = Desk::seen();
            while d.before != typed {
                d.mash(1);
            }
            assert_eq!(d.s.sight, Sight::Screen);
            d
        };
        // Deleted with the mouse (a selection, then Backspace): all of it, or the end of it.
        for before in ["", &typed[..second], &typed[..second + 7], &typed[..third + 4]] {
            let mut d = ready();
            (d.before, d.after) = (format!("{before}#"), String::new());
            d.clicked = true;
            assert_eq!(d.key(KeyClass::Backspace), Decision::Pass);
            d.mash(500);
            assert_eq!(d.page(), format!("{CODE}|"), "from {before:?}");
        }
        // Only clicked: into the middle, or at the very beginning.
        for at in [second + 3, 0, third] {
            let mut d = ready();
            d.by_mouse(&typed[..at], &typed[at..]);
            d.mash(500);
            assert_eq!(d.page(), format!("{CODE}|"), "clicked at {at}");
        }
        // A pause, and deleting bit by bit with Backspace after one.
        let mut d = ready();
        d.now += 5000;
        d.mash(3);
        d.now += 5000;
        for _ in 0..20 {
            d.key(KeyClass::Backspace);
        }
        d.mash(500);
        assert_eq!(d.page(), format!("{CODE}|"));
        // A line taken out of the middle: a picture is not read to the letter, so nothing is
        // typed into it on a guess, and nothing more of the code is deleted. The user is told.
        let mut d = ready();
        (d.before, d.after) = (format!("{}#", &typed[..second]), typed[third..].to_string());
        d.clicked = true;
        d.key(KeyClass::Backspace);
        d.mash(20);
        assert_eq!(d.page(), format!("{}|{}", &typed[..second], &typed[third..]));
        assert_eq!(d.s.state(), "lost");
        // Somewhere in the user's own text.
        let mut d = ready();
        d.by_mouse("quite something else of my own
", "");
        d.mash(20);
        assert_eq!(d.page(), "quite something else of my own
|");
        assert_eq!(d.s.state(), "lost");
    }

    #[test]
    fn by_line_and_column_a_picture_spares_selecting_to_count() {
        // The end deleted in an editor seen by its status bar: the picture shows that nothing of
        // the code is left after the cursor, so nothing has to be selected to find that out.
        let typed = &CODE[..CODE.find("show").unwrap()];
        let left = typed.find("    let b").unwrap();
        let mut d = Desk::new(status_bar);
        while d.before != typed {
            d.mash(1);
        }
        (d.before, d.after) = (format!("{}#", &typed[..left]), String::new());
        d.clicked = true;
        assert_eq!(d.key(KeyClass::Backspace), Decision::Pass);
        d.now += 50;
        let app = d.app.clone();
        let c = Ctx { now: d.now, ..ctx(1, Some(&app)) };
        assert_eq!(d.s.on_key(KeyClass::Char, &c), Decision::Sync);
        let read = status_bar(&d);
        assert!(d.s.asks_after(&read));
        let ask = d.s.ask().unwrap();
        assert!(d.s.note_seen(&d.picture().look(&ask.known(), true)));
        // (The cursor is at the start of the line "    let b": its indentation comes first.)
        assert_eq!(d.s.sync(&read, None), Found::Go { first: vec![Key::Text(' '); 4], pending: 1 });
        // Without it, and without the count, the place is not known.
        let mut d2 = Desk::new(status_bar);
        while d2.before != typed {
            d2.mash(1);
        }
        (d2.before, d2.after) = (format!("{}#", &typed[..left]), String::new());
        d2.clicked = true;
        d2.key(KeyClass::Backspace);
        d2.now += 50;
        let c = Ctx { now: d2.now, ..ctx(1, Some(&app)) };
        assert_eq!(d2.s.on_key(KeyClass::Char, &c), Decision::Sync);
        assert!(matches!(d2.s.sync(&status_bar(&d2), None), Found::Lost { .. }));
    }

    #[test]
    fn the_users_own_text_around_it_stays() {
        let mut d = Desk::new(edit_box);
        (d.before, d.after) = ("// mine\n".into(), "\n// end".into());
        d.mash(40);
        d.by_mouse("// mine\nfn main() {\n", "    let b\n// end");
        d.s.reached = CODE.find(" = 2").unwrap();
        d.s.pos = d.s.reached - 3 - 4;
        d.mash(500);
        assert_eq!(d.page(), format!("// mine\n{CODE}|\n// end"));
    }

    #[test]
    fn where_it_cannot_be_told_nothing_is_typed() {
        // In the middle of the user's own words: nothing, until the cursor is back.
        let mut d = Desk::new(edit_box);
        d.mash(30);
        let typed = d.before.clone();
        d.by_mouse("quite something else", "");
        assert_eq!(d.key(KeyClass::Char), Decision::Sync);
        d.mash(5);
        assert_eq!(d.page(), "quite something else|");
        assert_eq!(d.s.state(), "lost");
        d.by_mouse(&typed, "");
        d.mash(500);
        assert_eq!(d.before, CODE);

        // An editor that cannot be read, and a selection deleted in it.
        let mut d = Desk::new(unreadable);
        d.mash(30);
        d.clicked = true;
        assert_eq!(d.key(KeyClass::Backspace), Decision::Pass);
        assert_eq!(d.key(KeyClass::Char), Decision::Lost);
        assert_eq!(d.key(KeyClass::Char), Decision::Swallow);
        // "Type the copied code": the user says it is here.
        let app = d.app.clone();
        d.s.bind_here(1, 1, &app, EditorChoice::Auto, d.now);
        assert!(matches!(d.key(KeyClass::Char), Decision::Sync | Decision::Type { .. }));
        assert_eq!(d.s.state(), "typing");
    }

    #[test]
    fn by_line_and_column_among_the_users_own_lines() {
        let typed = &CODE[..CODE.find("show").unwrap()];
        let third = typed.find("    let b").unwrap();
        let mut d = Desk::new(status_bar);
        (d.before, d.after) = ("// one\n// two\n".into(), "\n// end\n".into());
        while !d.before.ends_with(typed) {
            d.mash(1);
        }
        assert_eq!(d.s.sight, Sight::Spot);
        // A line in the middle deleted, with the user's own text after the code.
        (d.before, d.after) = (format!("// one\n// two\n{}#", &typed[..12]), format!("{}\n// end\n", &typed[third..]));
        d.clicked = true;
        d.key(KeyClass::Backspace);
        d.mash(500);
        assert_eq!(d.page(), format!("// one\n// two\n{CODE}|\n// end\n"));
    }

    #[test]
    fn by_line_and_column_no_guessing_about_text_put_in() {
        let mut d = Desk::new(status_bar);
        d.mash(40);
        d.shortcut(0x56); // Ctrl+V: whatever was pasted
        assert_eq!(d.key(KeyClass::Char), Decision::Sync);
        assert_eq!(d.s.state(), "lost");
        let before = d.before.clone();
        d.mash(5);
        assert_eq!(d.before, before);
        // The user says it goes on here.
        let app = d.app.clone();
        d.s.bind_here(1, 1, &app, EditorChoice::Auto, d.now);
        d.mash(500);
        assert_eq!(d.before, CODE);
    }

    #[test]
    fn a_click_or_a_save_is_no_reason_to_stop() {
        for read in [edit_box, screen_reader, status_bar, shows_nothing, unreadable] {
            let mut d = Desk::new(read);
            d.mash(20);
            d.clicked = true;
            d.mash(5);
            d.shortcut(0x53); // Ctrl+S
            d.mash(5);
            d.now += 5000; // a long pause
            d.mash(500);
            assert_eq!(d.before, CODE);
        }
    }

    #[test]
    fn a_pause_is_no_reason_to_look() {
        // ZHU goes by its own record of the keys: however long the user thinks, the next key
        // types the next piece at once, in every kind of editor (looking takes time, and an
        // editor that is hard to see would stop the typing for nothing).
        let app = editor();
        for sight in [Sight::Text, Sight::Spot, Sight::Screen, Sight::None, Sight::Unproven] {
            let mut s = session("abcdef");
            assert_eq!(s.on_key(KeyClass::Char, &at(1, Some(&app), 0)), typed('a', 0));
            s.sight = sight;
            assert_eq!(s.on_key(KeyClass::Char, &at(1, Some(&app), 60_000)), typed('b', 1), "{sight:?}");
            // Delete and the arrows too: they type like any key.
            assert_eq!(s.on_key(KeyClass::Delete, &at(1, Some(&app), 120_000)), typed('c', 2), "{sight:?}");
            assert_eq!(s.on_key(KeyClass::Nav, &at(1, Some(&app), 180_000)), typed('d', 3), "{sight:?}");
        }
    }

    #[test]
    fn only_what_the_keys_cannot_tell_makes_it_look() {
        let app = editor();
        let ready = || {
            let mut s = session("abcdef");
            s.on_key(KeyClass::Char, &ctx(1, Some(&app)));
            s.sight = Sight::Screen;
            s
        };
        let chord = |vk: u32, ctrl: bool, win: bool, alt: bool| Ctx { chord: true, vk, ctrl, win, alt, ..ctx(1, Some(&app)) };
        // Saving, copying, switching windows, a shortcut of Windows: the text and the cursor stay.
        for c in [chord(0x53, true, false, false), chord(0x43, true, false, false), chord(0x09, false, false, true), chord(0x44, false, true, false)] {
            let mut s = ready();
            assert_eq!(s.on_key(KeyClass::Char, &c), Decision::Pass);
            assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), typed('b', 1));
        }
        // Pasting, undoing, going to the top of the file: the next key looks first.
        for c in [chord(0x56, true, false, false), chord(0x5A, true, false, false), chord(0x24, true, false, false)] {
            let mut s = ready();
            assert_eq!(s.on_key(KeyClass::Char, &c), Decision::Pass);
            assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), Decision::Sync);
        }
        // A click in the editor's window, and a selection made with Shift and an arrow.
        let mut s = ready();
        assert_eq!(s.on_key(KeyClass::Char, &Ctx { clicked: true, ..ctx(1, Some(&app)) }), Decision::Sync);
        let mut s = ready();
        assert_eq!(s.on_key(KeyClass::Nav, &Ctx { shift: true, ..ctx(1, Some(&app)) }), Decision::Pass);
        assert_eq!(s.on_key(KeyClass::Char, &ctx(1, Some(&app))), Decision::Sync);
    }

    #[test]
    fn another_window_gets_all_of_it() {
        let mut d = Desk::new(edit_box);
        d.mash(30);
        let app = d.app.clone();
        d.s.bind_here(2, 1, &app, EditorChoice::Auto, d.now);
        assert_eq!((d.s.pos, d.s.sight), (0, Sight::Unproven));
    }

    #[test]
    fn a_code_editor_gets_the_rest_again_instead_of_a_hole() {
        let typed = &CODE[..CODE.find("show").unwrap()];
        let mut s = session(CODE);
        s.target = Some(Bound { hwnd: 1, pid: 1, app: "VS Code".into(), profile: Profile::Code });
        s.sight = Sight::Text;
        s.base = Some(Page::default());
        let at = s.ends.partition_point(|&e| e <= typed.len());
        (s.pos, s.reached) = (at, typed.len());
        s.laid = true;
        s.needs_sync = true;
        let found = s.sync(&Read::Text { page: Page::new("fn main() {\n", "    let b = 2;\n    "), whole: false, spot: None }, None);
        let Found::Go { first, .. } = found else { panic!("{found:?}") };
        assert_eq!(text(&first), format!("{}<Delete>    ", "<S-Right>".repeat(19)));
        assert_eq!(text(&s.advance_by(1, Unit::Char).0), "l");
    }

    /// A session typing into a code editor, by hand: `typed` characters of CODE are there, with
    /// the empty line under them.
    #[test]
    fn a_page_told_in_part_is_not_gone_by_where_it_cannot_be_the_page() {
        // A page in a program made from a browser (FlowOra): told without its empty lines.
        let code = "a = 1\n\nb = 2\nc = 3";
        let mut s = session(code);
        s.target = Some(Bound { hwnd: 1, pid: 1, app: "FlowOra".into(), profile: Profile::Code });
        s.base = Some(Page::default());
        (s.pos, s.reached) = (s.ends.partition_point(|&e| e <= code.len()), code.len());
        s.sight = Sight::Text;
        let told = |before: &str| Read::Text { page: Page::new(before, ""), whole: false, spot: None };
        // Without a picture there is nothing else to go by.
        assert!(!s.wants_screen(&told("a = 1\nb = 2\nc = 3")));
        s.eyes = true;
        // As it stands, the cursor at the end of the code: gone by.
        assert!(!s.wants_screen(&told(code)));
        // Without its empty line, and where it does not say where in the code the cursor is: the
        // picture, also though the text was gone by until now.
        assert!(s.wants_screen(&told("a = 1\nb = 2\nc = 3")));
        assert!(s.wants_screen(&told("something else")));
        // An editor gone by its line and column stays with those.
        s.sight = Sight::Spot;
        assert!(!s.wants_screen(&Read::Text { page: Page::new("something else", ""), whole: false, spot: Some(Spot { line: 1, col: 1, selected: 0 }) }));
    }

    #[test]
    fn line_and_column_are_gone_by_before_a_text_told_in_part() {
        // VS Code, once it takes a screen reader to be there, tells the lines around the cursor
        // as well as the line and column.
        let typed = CODE.find(" = 1").unwrap();
        let both = Read::Text { page: Page::new(&CODE[..typed], ""), whole: false, spot: Some(Spot { line: 2, col: 10, selected: 0 }) };
        let mut s = in_code_editor(Sight::Unproven, typed);
        s.needs_sync = false;
        s.calibrate(&both, true);
        assert_eq!(s.sight, Sight::Spot);
        // Asked where it stands before that was seen: the text is not taken up meanwhile.
        let mut s = in_code_editor(Sight::Unproven, typed);
        s.sync(&both, None);
        assert_eq!(s.sight, Sight::Unproven);
        // With the text alone, it is what there is.
        let mut s = in_code_editor(Sight::Unproven, typed);
        s.needs_sync = false;
        s.calibrate(&Read::Text { page: Page::new(&CODE[..typed], ""), whole: false, spot: None }, true);
        assert_eq!(s.sight, Sight::Text);
    }

    #[test]
    fn an_editor_whose_text_is_no_longer_given_is_seen_by_its_picture() {
        // Its text followed the typing at first and was gone by; then it was seen not to be the
        // page (win.rs) and is not given any more. Without a picture nothing would be typed again.
        let typed = 30;
        let mut s = in_code_editor(Sight::Text, typed);
        assert!(!s.wants_screen(&Read::NoText));
        s.eyes = true;
        assert!(s.wants_screen(&Read::NoText));
        let seen = Read::Seen(Look { seen: Seen::At(Place::On { at: typed, blank: false }), around: None, cell: None });
        assert!(matches!(s.sync(&seen, None), Found::Go { .. }));
        assert_eq!(s.sight, Sight::Screen);
    }

    fn in_code_editor(sight: Sight, typed: usize) -> Session {
        let mut s = session(CODE);
        s.target = Some(Bound { hwnd: 1, pid: 1, app: "VS Code".into(), profile: Profile::Code });
        s.sight = sight;
        s.base = Some(Page::default());
        s.origin = Some(Origin { line: 1, col: 1, tab: 4, after: None });
        (s.pos, s.reached) = (s.ends.partition_point(|&e| e <= typed), typed);
        s.laid = true;
        s.needs_sync = true;
        s.moved = true;
        s
    }

    #[test]
    fn typed_over_everything_a_code_editor_first_loses_the_selection() {
        let app = editor();
        let mut s = session("a\nb");
        s.sight = Sight::None;
        let Decision::Type { keys, .. } = s.on_key(KeyClass::Char, &ctx(1, Some(&app))) else { panic!() };
        assert_eq!(text(&keys), "<Escape><Enter>0<S-Home><S-Home><Backspace><Left>a");
        let all = Ctx { chord: true, ctrl: true, vk: 0x41, ..ctx(1, Some(&app)) };
        assert_eq!(s.on_key(KeyClass::Char, &all), Decision::Pass);
        // Escape, the first key of the piece, would only let go of the selection.
        let Decision::Type { keys, from, .. } = s.on_key(KeyClass::Char, &ctx(1, Some(&app))) else { panic!() };
        assert_eq!((from, text(&keys).as_str()), (0, "<Delete><Escape><Enter>0<S-Home><S-Home><Backspace><Left>a"));
    }

    #[test]
    fn the_cursor_on_the_empty_line_under_the_code_goes_back_up() {
        let typed = CODE.find(" = 1").unwrap();
        // An editor whose text is read to the letter: the line break stands before the cursor.
        let mut s = in_code_editor(Sight::Text, typed);
        let found = s.sync(&Read::Text { page: Page::new(&format!("{}\n", &CODE[..typed]), ""), whole: true, spot: None }, None);
        assert_eq!(found, Found::Go { first: vec![Key::Tap(Nav::Left)], pending: 0 });
        assert!(s.laid);
        // Behind a closer the editor put after the code as well.
        let typed = CODE.find(") {").unwrap();
        let mut s = in_code_editor(Sight::Text, typed);
        let found = s.sync(&Read::Text { page: Page::new(&format!("{})\n", &CODE[..typed]), ""), whole: true, spot: None }, None);
        assert_eq!(found, Found::Go { first: vec![Key::Tap(Nav::Left); 2], pending: 0 });
        // The same in a browser's page (win.rs makes the empty line the cursor is in show).
        let typed = CODE.find(" = 1").unwrap();
        let mut s = in_code_editor(Sight::Text, typed);
        s.base = Some(Page::new("", "\n"));
        let found = s.sync(&Read::Text { page: Page::new(&format!("{}\n", &CODE[..typed]), "\n"), whole: false, spot: None }, None);
        assert_eq!(found, Found::Go { first: vec![Key::Tap(Nav::Left)], pending: 0 });
        // At the end of the code nothing is pressed.
        let mut s = in_code_editor(Sight::Text, typed);
        s.base = Some(Page::new("", "\n"));
        let found = s.sync(&Read::Text { page: Page::new(&CODE[..typed], "\n"), whole: false, spot: None }, None);
        assert_eq!(found, Found::Go { first: vec![], pending: 0 });
    }

    #[test]
    fn by_line_and_column_the_same() {
        let typed = CODE.find(" = 1").unwrap();
        let (line, col) = (2, 10);
        let at = |line: usize, col: usize| Read::Text { page: Page::default(), whole: false, spot: Some(Spot { line, col, selected: 0 }) };
        let mut s = in_code_editor(Sight::Spot, typed);
        // On the line under the code: back up, and looked at again.
        assert_eq!(s.sync(&at(line + 1, 1), None), Found::Hop { first: vec![Key::Tap(Nav::Left)] });
        // Left landed behind a closer: back over it.
        assert_eq!(s.sync(&at(line, col + 1), None), Found::Go { first: vec![Key::Tap(Nav::Left)], pending: 0 });
        assert!(!s.needs_sync && s.laid);
    }

    #[test]
    fn whole_lines_gone_in_a_code_editor_are_put_in_above_the_rest() {
        // By line and column, with the picture saying that the rest of the code follows the
        // cursor: the second and third line are gone, the cursor is at the beginning of the fourth.
        let typed = CODE.len();
        let (from, until) = (CODE.find("    let a").unwrap(), CODE.find("    show").unwrap());
        let mut s = in_code_editor(Sight::Spot, typed);
        s.laid = false;
        s.edited = true;
        s.seen_hole = Some((from, until));
        let found = s.sync(&Read::Text { page: Page::default(), whole: false, spot: Some(Spot { line: 2, col: 1, selected: 0 }) }, None);
        assert_eq!(found, Found::Go { first: vec![], pending: 0 });
        let (keys, ..) = s.advance_by(500, Unit::Char);
        // An empty line is made above the cursor's line first (without Enter right before that
        // line's own spaces, plan.rs `lay_above`), the two lines typed, and Right goes back down
        // to the rest; the next key looks where that is.
        let above = "0<Left><Escape><Enter>0<S-Home><S-Home><Backspace><Delete><Left>";
        assert_eq!(text(&keys), format!("{above}    let a = 1<Escape>;<Escape><Right>{above}    let b = 2<Escape>;<Escape><Right>"));
        assert!(s.needs_sync && s.gap.is_none());
        assert_eq!(s.offset(s.pos), until + 4);
        // Then, by line and column again: only moved, so over the rest to its end.
        let found = s.sync(&Read::Text { page: Page::default(), whole: false, spot: Some(Spot { line: 4, col: 1, selected: 0 }) }, None);
        assert_eq!(found, Found::Go { first: vec![Key::Tap(Nav::Right); typed - until], pending: 0 });
    }

    #[test]
    fn after_a_selection_deleted_with_the_mouse_the_empty_line_under_the_code_is_looked_for() {
        let typed = CODE.find("    let b").unwrap() + 9; // "    let b"
        let (line, col) = (3, 10);
        let at = |line: usize, col: usize| Read::Text { page: Page::default(), whole: false, spot: Some(Spot { line, col, selected: 0 }) };
        let deleted = || {
            let mut s = in_code_editor(Sight::Spot, typed);
            (s.edited, s.clicked) = (true, true);
            s
        };
        // By line and column. The line is there and empty: Right, End, and Left back up.
        let mut s = deleted();
        assert_eq!(s.sync(&at(line, col), None), Found::Hop { first: vec![Key::Tap(Nav::Right)] });
        assert_eq!(s.sync(&at(line + 1, 1), None), Found::Hop { first: vec![Key::Tap(Nav::End)] });
        assert_eq!(s.sync(&at(line + 1, 1), None), Found::Hop { first: vec![Key::Tap(Nav::Left)] });
        assert_eq!(s.sync(&at(line, col), None), Found::Go { first: vec![], pending: 0 });
        assert!(s.laid && !s.needs_sync);
        // The user's own text stands in the line under the code: back up, and a line is made.
        let mut s = deleted();
        s.sync(&at(line, col), None);
        s.sync(&at(line + 1, 1), None);
        assert_eq!(s.sync(&at(line + 1, 8), None), Found::Hop { first: vec![Key::Tap(Nav::Left); 8] });
        assert_eq!(s.sync(&at(line, col), None), Found::Go { first: vec![], pending: 0 });
        assert!(!s.laid);
        // The end of the page: Right goes nowhere.
        let mut s = deleted();
        s.sync(&at(line, col), None);
        assert_eq!(s.sync(&at(line, col), None), Found::Go { first: vec![], pending: 0 });
        assert!(!s.laid);
        // In a picture of the window: Right, and the cursor is seen on an empty row under the code.
        let seen = |place: Place| Read::Seen(Look { seen: Seen::At(place), around: None, cell: None });
        let mut s = deleted();
        s.sight = Sight::Screen;
        s.eyes = true;
        assert_eq!(s.sync(&seen(Place::On { at: typed, blank: false }), None), Found::Hop { first: vec![Key::Tap(Nav::Right)] });
        assert_eq!(s.sync(&seen(Place::Past { at: typed, back: 1, under: true }), None), Found::Hop { first: vec![Key::Tap(Nav::Left)] });
        assert_eq!(s.sync(&seen(Place::On { at: typed, blank: false }), None), Found::Go { first: vec![], pending: 0 });
        assert!(s.laid);
        // Nothing under it: the cursor stays where it is.
        let mut s = deleted();
        s.sight = Sight::Screen;
        s.sync(&seen(Place::On { at: typed, blank: false }), None);
        assert_eq!(s.sync(&seen(Place::On { at: typed, blank: false }), None), Found::Go { first: vec![], pending: 0 });
        assert!(!s.laid);
    }

    #[test]
    fn a_piece_gone_inside_a_line_is_typed_again_with_the_rest_of_its_line() {
        // "let a = 1;" lost its " a": by line and column, with the picture saying so.
        let typed = CODE.len();
        let at_ = CODE.find(" a = 1").unwrap();
        let end = CODE.find("\n    let b").unwrap();
        let mut s = in_code_editor(Sight::Spot, typed);
        s.edited = true;
        s.seen_inline = Some(at_);
        let found = s.sync(&Read::Text { page: Page::default(), whole: false, spot: Some(Spot { line: 2, col: 8, selected: 0 }) }, None);
        // The rest of the line is taken away (a space typed over it and deleted)...
        assert_eq!(found, Found::Go { first: vec![Key::ShiftTap(Nav::End), Key::ShiftTap(Nav::End), Key::Text(' '), Key::Tap(Nav::Backspace)], pending: 0 });
        // ... the line typed to its end, and Right goes to the line under it, which is looked at.
        let (keys, ..) = s.advance_by(500, Unit::Char);
        assert_eq!(text(&keys), " a = 1<Escape>;<Escape><Right>");
        assert!(s.needs_sync && s.edited && s.gap.is_none());
        assert_eq!(s.offset(s.pos), end + 5);
        // There the picture shows all of the rest: over it to its end.
        s.seen_behind = Some(end + 1);
        let found = s.sync(&Read::Text { page: Page::default(), whole: false, spot: Some(Spot { line: 3, col: 1, selected: 0 }) }, None);
        assert_eq!(found, Found::Go { first: vec![Key::Tap(Nav::Right); typed - end - 1], pending: 0 });
        // In a picture of the window alone; in the last line typed the code just goes on from there.
        let mut s = in_code_editor(Sight::Screen, end);
        s.edited = true;
        let found = s.sync(&Read::Seen(Look { seen: Seen::At(Place::Inline { at: at_ }), around: None, cell: None }), None);
        assert!(matches!(found, Found::Go { ref first, .. } if first.len() == 4), "{found:?}");
        assert_eq!((s.reached, s.gap), (at_, None));
    }

    #[test]
    fn a_browsers_page_without_its_empty_lines_says_the_cursor_only_moved() {
        let code = "alpha = first_value;\n\nbeta = second_value;\ngamma";
        let mut s = session(code);
        s.target = Some(Bound { hwnd: 1, pid: 1, app: "FlowOra".into(), profile: Profile::Code });
        s.sight = Sight::Text;
        s.base = Some(Page::new("", "\n"));
        (s.pos, s.reached) = (code.len(), code.len());
        s.needs_sync = true;
        s.moved = true;
        // Ctrl+Home: all of it after the cursor, told without the empty line.
        let found = s.sync(&Read::Text { page: Page::new("", "alpha = first_value;\nbeta = second_value;\ngamma\n"), whole: false, spot: None }, None);
        assert_eq!(found, Found::Hop { first: vec![Key::Tap(Nav::Right); code.len()] });
        assert!(s.syncing);
        let found = s.sync(&Read::Text { page: Page::new("alpha = first_value;\nbeta = second_value;\ngamma", "\n"), whole: false, spot: None }, None);
        assert_eq!(found, Found::Go { first: vec![], pending: 0 });
    }

    #[test]
    fn keys() {
        assert_eq!(key_class(0x41, true), KeyClass::Char);
        assert_eq!(key_class(0x0D, false), KeyClass::Char);
        assert_eq!(key_class(0xBE, true), KeyClass::Char); // "."
        assert_eq!(key_class(0xC1, true), KeyClass::Char); // a sign on another layout
        assert_eq!(key_class(0x25, false), KeyClass::Nav); // left arrow
        assert_eq!(key_class(0x2E, false), KeyClass::Delete);
        assert_eq!(key_class(0x70, false), KeyClass::Nav); // F1
        assert_eq!(key_class(0xA0, false), KeyClass::Modifier); // left Shift
        assert_eq!(key_class(0x14, false), KeyClass::Modifier); // Caps Lock
        assert_eq!(key_class(0xAF, false), KeyClass::Modifier); // volume up
        assert_eq!(key_class(0x08, false), KeyClass::Backspace);
    }

    #[test]
    fn names() {
        assert_eq!(app_info("CODE.EXE", false).name, "VS Code");
        assert_eq!(app_info("myeditor.exe", false).name, "Myeditor");
        assert_eq!(app_info("myeditor.exe", false).kind, AppKind::Other);
        let profile = |exe: &str| EditorChoice::Auto.profile(&app_info(exe, false));
        assert_eq!((profile("idea64.exe"), profile("PyCharm64.exe"), profile("studio64.exe")), (Profile::Jet, Profile::Jet, Profile::Jet));
        assert_eq!((profile("Code.exe"), profile("chrome.exe"), profile("notepad.exe")), (Profile::Code, Profile::Code, Profile::Plain));
    }
}
