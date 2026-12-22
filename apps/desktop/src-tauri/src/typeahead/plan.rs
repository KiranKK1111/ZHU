//! What to press for each piece of the code, without Windows: kept apart so it can be tested.
//!
//! The code becomes a list of steps, one per character, and one per line break together with the
//! next line's indentation. A key the user presses types one or more steps forward (the unit in
//! Settings); Backspace takes the last step back. The steps are the same in every program; what is
//! pressed for them depends on the program (its profile):
//!
//!   * `Plain` (Notepad, a terminal, a program ZHU does not know): the text exactly as it is, line
//!     breaks as Enter and the indentation as typed spaces and tabs.
//!   * `Code` (VS Code, the JetBrains IDEs, Visual Studio, Notepad++, Sublime, code editors in a
//!     browser): these editors react to what is typed, each in its own way. Enter after `{` or
//!     `/**` adds lines of their own, indents, goes on with a comment; brackets and quotes get
//!     their closers; a closing bracket that begins a line is indented again (a JetBrains IDE
//!     then formats the whole block); a completion list takes Enter or a sign as "accept". So
//!     ZHU presses nothing they react to:
//!       - Enter is only ever pressed on an empty line. The line under the one being typed is
//!         made beforehand ("laid"): Enter, whatever the editor put on the new line is taken
//!         away, and Left goes back up. A line break of the code is then just Right, from the
//!         end of the line onto that empty line, where the next one is laid first.
//!       - Before Right, Escape closes any completion list, and when the editor may have put
//!         closers after the cursor, Shift+End selects them (twice: the second reaches the end
//!         of a wrapped line), a space replaces them and Backspace takes the space. (Never
//!         Delete alone: with nothing selected it would join the lines.)
//!       - What an editor put on a new line is taken away with a `0`, Shift+Home twice and
//!         Backspace: Home goes to the line's first sign and, from there, to its start, in every
//!         one of them; behind the `0` the first sign is never after the cursor (where the
//!         user's own text may stand), and there is always something to delete.
//!       - A closing bracket that begins a line is typed behind a `0`, which is then taken
//!         away: while it is typed it does not begin the line, so nothing is indented or
//!         formatted. Each line ends up exactly as in the code.
//!       - Escape also comes before a sign that follows a name (`foo(`, `bar.`), which some
//!         editors take as "accept the completion". A closer typed where the editor already put
//!         one replaces it (the editors "type over" their own closers).
//!   * `Jet` (the JetBrains IDEs): as `Code`, without Escape. Their completion list does not
//!     take a sign as "accept", an arrow or Shift+End closes it, and a key that comes right
//!     behind an Escape is sometimes lost there (a sign, or the Enter that makes a line).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Plain,
    Code,
    Jet,
}

/// How much one key press types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Char,
    Word,
    Line,
    /// The first key types all of it, at a steady pace.
    All,
}

impl Unit {
    pub fn parse(s: &str) -> Unit {
        match s {
            "word" => Unit::Word,
            "line" => Unit::Line,
            "all" => Unit::All,
            _ => Unit::Char,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Enter,
    Home,
    End,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
}

/// One thing to press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A character, sent as the character itself (any keyboard layout, any language).
    Text(char),
    Tap(Nav),
    /// With Shift held.
    ShiftTap(Nav),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Char {
        ch: char,
        /// Comes right after a letter, digit or underscore on the same line.
        after_word: bool,
        /// The first sign of its line (not of the code's first line).
        leads: bool,
        /// A line break comes later in the code.
        ahead: bool,
    },
    /// A line break and the next line's indentation.
    Newline {
        indent: String,
        /// The line before it opened a bracket, a quote or a comment, which a code editor may
        /// have closed.
        clear_rest: bool,
        /// Another line break comes later in the code.
        ahead: bool,
        /// The line before it ends with a letter, digit or underscore: a completion list may be open.
        after_word: bool,
        /// Exactly one more line break comes later: the line after this one is the code's last.
        last_next: bool,
    },
}

pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

const OPENERS: [char; 7] = ['(', '[', '{', '<', '"', '\'', '`'];
const CLOSERS: [char; 3] = ['}', ')', ']'];

/// The steps for a piece of code (line breaks already "\n").
pub fn steps(code: &str) -> Vec<Step> {
    let mut out = Vec::with_capacity(code.len());
    let mut previous: Option<&str> = None;
    for line in code.split('\n') {
        let body = match previous {
            None => line,
            Some(prev) => {
                let cut = line.len() - line.trim_start_matches([' ', '\t']).len();
                let clear_rest = prev.contains(OPENERS) || prev.contains("/*");
                let after_word = prev.chars().last().is_some_and(is_word);
                out.push(Step::Newline { indent: line[..cut].to_string(), clear_rest, ahead: false, after_word, last_next: false });
                &line[cut..]
            }
        };
        let mut after_word = false;
        let mut leads = previous.is_some();
        for ch in body.chars() {
            out.push(Step::Char { ch, after_word, leads, ahead: false });
            after_word = is_word(ch);
            leads = false;
        }
        previous = Some(line);
    }
    let mut later = 0;
    for step in out.iter_mut().rev() {
        match step {
            Step::Char { ahead, .. } => *ahead = later > 0,
            Step::Newline { ahead, last_next, .. } => {
                *ahead = later > 0;
                *last_next = later == 1;
                later += 1;
            }
        }
    }
    out
}

/// Takes away what stands before the cursor on its line (the indentation an editor made, the
/// `*` of a comment it went on with), whatever there is, and also when there is nothing.
fn empty_before(profile: Profile, out: &mut Vec<Key>) {
    out.extend([Key::Text('0'), Key::ShiftTap(Nav::Home), Key::ShiftTap(Nav::Home), Key::Tap(gone(profile))]);
}

/// Makes an empty line under the cursor's line and comes back: the line the code goes on in.
/// `escape`: first close a completion list, which would take the Enter. (Not in a JetBrains IDE:
/// a key behind an Escape is sometimes lost there, and a lost Enter is a lost line. A line is
/// laid there only where no list is open: before the first piece, and after the cursor moved.)
fn lay(profile: Profile, out: &mut Vec<Key>) {
    if profile == Profile::Code {
        out.push(Key::Tap(Nav::Escape));
    }
    out.push(Key::Tap(Nav::Enter));
    empty_before(profile, out);
    out.push(Key::Tap(Nav::Left));
}

/// Makes an empty line above the cursor's line and goes there. The cursor is at the beginning of
/// a line that holds text (the code that follows a piece that is missing), and that line must stay
/// as it is, its indentation too. Enter is never pressed right before its spaces: some editors
/// take them away and indent the line as they see fit (seen in FlowOra). A `0` goes in first, and
/// Enter before that; what the editor puts before it on the way down is selected together with a
/// second `0` and deleted, and then the first `0`.
fn lay_above(out: &mut Vec<Key>) {
    out.extend([Key::Text('0'), Key::Tap(Nav::Left), Key::Tap(Nav::Escape), Key::Tap(Nav::Enter)]);
    empty_before(Profile::Code, out);
    out.extend([Key::Tap(Nav::Delete), Key::Tap(Nav::Left)]);
}

/// The key that deletes what is selected. In a JetBrains IDE the key that comes right behind a
/// Backspace is sometimes lost (measured: 8 times in 300, and never behind Delete), so there
/// ZHU deletes with Delete only, and never has a Backspace followed by an arrow.
fn gone(profile: Profile) -> Nav {
    if profile == Profile::Jet { Nav::Delete } else { Nav::Backspace }
}

/// Takes away what an editor put after the cursor on its line (closers), whatever there is, and
/// also when there is nothing.
pub fn clear_after(profile: Profile, out: &mut Vec<Key>) {
    if profile == Profile::Jet {
        // A `0`, back before it, select from there to the line's end, Delete: something is
        // always selected, so Delete never joins the next line. (As few keys as will do: each
        // key that is not a character has to wait its turn there, mod.rs `type_keys`.)
        out.extend([Key::Text('0'), Key::Tap(Nav::Left), Key::ShiftTap(Nav::End), Key::Tap(Nav::Delete)]);
    } else {
        out.extend([Key::ShiftTap(Nav::End), Key::ShiftTap(Nav::End), Key::Text(' '), Key::Tap(Nav::Backspace)]);
    }
}

/// What is pressed to type a step. `laid`: an empty line of ZHU's own stands under the cursor's
/// line (code editors); kept up to date here.
/// `over`: the line under the cursor's is not an empty one ZHU laid but the code that follows a
/// piece being put in again (`arrive_over`).
fn forward_over(step: &Step, profile: Profile, laid: &mut bool, over: bool, out: &mut Vec<Key>) {
    match (step, profile) {
        (Step::Char { ch, .. }, Profile::Plain) => out.push(Key::Text(*ch)),
        (Step::Char { ch, after_word, leads, ahead }, Profile::Code | Profile::Jet) => {
            if *ahead && !*laid {
                lay(profile, out);
                *laid = true;
            }
            if *leads && CLOSERS.contains(ch) {
                if profile == Profile::Jet {
                    out.extend([Key::Text('0'), Key::Text(*ch), Key::Tap(Nav::Left), Key::Tap(Nav::Left), Key::Tap(Nav::Delete), Key::Tap(Nav::Right)]);
                } else {
                    out.extend([Key::Text('0'), Key::Text(*ch), Key::Tap(Nav::Left), Key::Tap(Nav::Backspace), Key::Tap(Nav::Right)]);
                }
                return;
            }
            if profile == Profile::Code && *after_word && !is_word(*ch) && !ch.is_whitespace() {
                out.push(Key::Tap(Nav::Escape));
            }
            out.push(Key::Text(*ch));
        }
        (Step::Newline { indent, .. }, Profile::Plain) => {
            out.push(Key::Tap(Nav::Enter));
            out.extend(indent.chars().map(Key::Text));
        }
        (Step::Newline { .. }, Profile::Code | Profile::Jet) => {
            leave(step, profile, laid, out);
            arrive_over(step, profile, laid, over, out);
        }
    }
}

/// The first half of a line break in a code editor: out of the line that is done, onto the
/// empty line under it. (Alone where the next line stands there already: the end of a piece that
/// was missing in the middle.)
pub fn leave(step: &Step, profile: Profile, laid: &mut bool, out: &mut Vec<Key>) {
    let (Step::Newline { clear_rest, after_word, .. }, Profile::Code | Profile::Jet) = (step, profile) else { return };
    if profile == Profile::Code {
        out.push(Key::Tap(Nav::Escape));
    }
    if *clear_rest {
        clear_after(profile, out);
    }
    if *laid {
        out.push(Key::Tap(Nav::Right));
    } else {
        // No line was laid (typing went on at a place the user pointed at).
        if profile == Profile::Jet && *after_word && !*clear_rest {
            // A completion list would take the Enter: a step left and back closes it.
            out.extend([Key::Tap(Nav::Left), Key::Tap(Nav::Right)]);
        }
        out.push(Key::Tap(Nav::Enter));
        empty_before(profile, out);
    }
    *laid = false;
}

/// The second half: the line after this one is laid, and this one's indentation typed. (Alone
/// where the line break stands already and its line is gone: the beginning of a piece that is
/// missing in the middle, with the cursor at the beginning of the line that follows it.)
#[cfg(test)]
pub fn arrive(step: &Step, profile: Profile, laid: &mut bool, out: &mut Vec<Key>) {
    arrive_over(step, profile, laid, false, out)
}

/// `over`: the cursor is at the beginning of a line that holds the code that follows (a piece
/// missing in the middle is being put in above it), not on an empty line.
pub fn arrive_over(step: &Step, profile: Profile, laid: &mut bool, over: bool, out: &mut Vec<Key>) {
    let (Step::Newline { indent, ahead, last_next, .. }, Profile::Code | Profile::Jet) = (step, profile) else { return };
    *laid = *ahead;
    if *ahead && profile == Profile::Jet {
        // With as few keys as will do: Enter at the beginning of this line, which is empty
        // but for spaces the IDE made (it takes those along to the new line), and Up, back to
        // the beginning of this now empty line. The spaces the IDE gives the new line go the
        // same way when that line is come to; only the code's last line, which gets no Enter
        // (and may hold the user's own text), is emptied here.
        out.push(Key::Tap(Nav::Enter));
        if *last_next {
            empty_before(profile, out);
        }
        out.push(Key::Tap(Nav::Up));
    } else if *ahead && over {
        lay_above(out);
    } else if *ahead {
        lay(profile, out);
    }
    out.extend(indent.chars().map(Key::Text));
}

/// Before the first piece of the code is typed at the beginning of a line that holds text which
/// must stay (the first lines of the code are missing above it): an empty line for it. False:
/// not needed here.
pub fn open_above(profile: Profile, out: &mut Vec<Key>) -> bool {
    if profile != Profile::Code {
        return false;
    }
    lay_above(out);
    true
}

/// What is pressed to take a step back (the user pressed Backspace). `first`: it is the code's
/// first step, so nothing of ZHU's is left after it.
pub fn backward(step: &Step, first: bool, profile: Profile, laid: &mut bool, out: &mut Vec<Key>) {
    match (step, profile) {
        (Step::Char { .. }, Profile::Plain) => out.push(Key::Tap(Nav::Backspace)),
        (Step::Newline { indent, .. }, Profile::Plain) => {
            for _ in 0..=indent.chars().count() {
                out.push(Key::Tap(Nav::Backspace));
            }
        }
        (Step::Char { .. }, Profile::Code | Profile::Jet) => {
            out.push(Key::Tap(Nav::Backspace));
            if first && *laid {
                // The empty line under it goes too.
                out.push(Key::Tap(Nav::Delete));
                *laid = false;
            }
        }
        // The line's indentation is taken away (never with Backspace alone: in the spaces at a
        // line's start some editors take the line break along), then the empty line under it,
        // and Left goes to the end of the line before: this line is now the empty one under it.
        (Step::Newline { .. }, Profile::Code) => {
            empty_before(profile, out);
            if *laid {
                out.push(Key::Tap(Nav::Delete));
            }
            out.push(Key::Tap(Nav::Left));
            *laid = !first;
            if first {
                out.push(Key::Tap(Nav::Delete));
            }
        }
        // In a JetBrains IDE the empty line under this one may hold spaces the IDE made: it
        // stays as it is, and this line goes instead (emptied, then joined to the one before,
        // from that one's end).
        (Step::Newline { .. }, Profile::Jet) => {
            empty_before(profile, out);
            out.push(Key::Tap(Nav::Left));
            if *laid {
                out.push(Key::Tap(Nav::Delete));
            }
            *laid = !first;
            if first {
                out.push(Key::Tap(Nav::Delete));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Sign,
    Newline,
}

fn class(step: &Step) -> Class {
    match step {
        Step::Newline { .. } => Class::Newline,
        Step::Char { ch, .. } if is_word(*ch) => Class::Word,
        Step::Char { ch, .. } if ch.is_whitespace() => Class::Space,
        Step::Char { .. } => Class::Sign,
    }
}

/// Where one key press from `pos` ends.
pub fn advance(steps: &[Step], pos: usize, unit: Unit) -> usize {
    let len = steps.len();
    if pos >= len {
        return len;
    }
    match unit {
        Unit::Char => pos + 1,
        Unit::All => len,
        Unit::Word => {
            let first = class(&steps[pos]);
            let mut end = pos + 1;
            if first == Class::Newline {
                return end;
            }
            while end < len && class(&steps[end]) == first {
                end += 1;
            }
            // A word takes the spaces after it along.
            if first != Class::Space {
                while end < len && class(&steps[end]) == Class::Space {
                    end += 1;
                }
            }
            end
        }
        Unit::Line => {
            let mut end = pos;
            if class(&steps[end]) == Class::Newline {
                end += 1;
            }
            while end < len && class(&steps[end]) != Class::Newline {
                end += 1;
            }
            end
        }
    }
}

/// Everything pressed to type the steps `from..to`.
pub fn forward_range(steps: &[Step], from: usize, to: usize, profile: Profile, laid: &mut bool) -> Vec<Key> {
    forward_range_over(steps, from, to, profile, laid, false)
}

/// `over`: as in `arrive_over`.
pub fn forward_range_over(steps: &[Step], from: usize, to: usize, profile: Profile, laid: &mut bool, over: bool) -> Vec<Key> {
    let mut out = Vec::new();
    for step in &steps[from.min(steps.len())..to.min(steps.len())] {
        forward_over(step, profile, laid, over, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(keys: &[Key]) -> String {
        keys.iter()
            .map(|k| match k {
                Key::Text(c) => c.to_string(),
                Key::Tap(n) => format!("<{n:?}>"),
                Key::ShiftTap(n) => format!("<S-{n:?}>"),
            })
            .collect()
    }

    fn all(code: &str, profile: Profile) -> String {
        let s = steps(code);
        text(&forward_range(&s, 0, s.len(), profile, &mut false))
    }

    const LAY: &str = "<Escape><Enter>0<S-Home><S-Home><Backspace><Left>";
    const CLEAR: &str = "<S-End><S-End> <Backspace>";
    const JET: &str = "<Enter>0<S-Home><S-Home><Delete><Left>";
    const JET_CLEAR: &str = "0<Left><S-End><Delete>";

    #[test]
    fn plain_types_the_code_exactly() {
        assert_eq!(all("def f(x):\n\treturn x + 1\n\nprint(f(2))", Profile::Plain), "def f(x):<Enter>\treturn x + 1<Enter><Enter>print(f(2))");
    }

    #[test]
    fn a_code_editor_only_gets_enter_on_an_empty_line() {
        assert_eq!(
            all("if (a) {\n    b();\n}", Profile::Code),
            format!("{LAY}if (a<Escape>) {{<Escape>{CLEAR}<Right>{LAY}    b<Escape>();<Escape>{CLEAR}<Right>0}}<Left><Backspace><Right>")
        );
        // One line: nothing but the line itself.
        assert_eq!(all("a = 1", Profile::Code), "a = 1");
        // A JetBrains IDE: no Escape, and nothing deleted with Backspace.
        assert_eq!(all("if (a) {\n    b();\n}", Profile::Jet), format!("{JET}if (a) {{{JET_CLEAR}<Right><Enter>0<S-Home><S-Home><Delete><Up>    b();{JET_CLEAR}<Right>0}}<Left><Left><Delete><Right>"));
        // A line that is not the last but one is laid with Enter and Up alone.
        assert!(all("a\nb\nc\nd", Profile::Jet).starts_with(&format!("{JET}a<Right><Enter><Up>b<Right><Enter>0")));
    }

    #[test]
    fn a_line_without_openers_is_not_cleared() {
        let keys = all("x = 1\ny = 2", Profile::Code);
        assert!(!keys.contains("<S-End>"));
        assert!(all("/** Doc\n */", Profile::Code).contains(CLEAR));
    }

    #[test]
    fn crlf_is_never_seen_here_but_tabs_and_unicode_are_kept() {
        assert_eq!(all("ä\t→", Profile::Plain), "ä\t→");
    }

    #[test]
    fn units() {
        let s = steps("let ab = 1;\n  x");
        // l e t ' ' a b ' ' = ' ' 1 ; NL x  (NL carries the indentation)
        assert_eq!(s.len(), 13);
        assert_eq!(advance(&s, 0, Unit::Char), 1);
        assert_eq!(advance(&s, 0, Unit::Word), 4); // "let "
        assert_eq!(advance(&s, 4, Unit::Word), 7); // "ab "
        assert_eq!(advance(&s, 7, Unit::Word), 9); // "= "
        assert_eq!(advance(&s, 9, Unit::Word), 10); // "1"
        assert_eq!(advance(&s, 0, Unit::Line), 11); // the first line, up to the break
        assert_eq!(advance(&s, 11, Unit::Line), 13); // the break, its indentation, and "x"
        assert_eq!(advance(&s, 11, Unit::Word), 12); // a break is a word of its own
        assert_eq!(advance(&s, 3, Unit::All), s.len());
        assert_eq!(advance(&s, s.len(), Unit::Char), s.len());
    }

    #[test]
    fn backward_never_presses_backspace_past_the_step() {
        let s = steps("a\n    b\nc");
        let mut keys = Vec::new();
        backward(&s[1], false, Profile::Plain, &mut false, &mut keys);
        assert_eq!(keys.iter().filter(|k| **k == Key::Tap(Nav::Backspace)).count(), 5);
        keys.clear();
        let mut laid = true;
        backward(&s[1], false, Profile::Code, &mut laid, &mut keys);
        assert_eq!(text(&keys), "0<S-Home><S-Home><Backspace><Delete><Left>");
        assert!(laid);
        keys.clear();
        backward(&s[0], true, Profile::Code, &mut laid, &mut keys);
        assert_eq!(text(&keys), "<Backspace><Delete>");
        assert!(!laid);
    }

    /// An editor that does to typed code what code editors do, each in its most meddling way:
    /// closers for brackets and quotes (typed over, and deleted along with their opener), lines
    /// of its own after `{` and `/**`, indentation, a comment's `*`, a closing bracket that
    /// begins a line indented its own way, and a completion list that takes Enter or a sign.
    struct Smart {
        text: Vec<char>,
        at: usize,
        mark: Option<usize>,
        list: bool,
        /// A sign typed while the completion list is open accepts the completion (VS Code); in
        /// a JetBrains IDE only Enter does.
        signs_accept: bool,
        /// Enter right before a line's spaces takes them away and indents the line as the lines
        /// above it are (FlowOra's editor), the cursor behind the new spaces.
        strips: bool,
    }

    impl Smart {
        fn new(before: &str, after: &str, profile: Profile) -> Smart {
            Smart { text: before.chars().chain(after.chars()).collect(), at: before.chars().count(), mark: None, list: false, signs_accept: profile != Profile::Jet, strips: false }
        }

        fn page(&self) -> String {
            let (a, b) = self.text.split_at(self.at);
            format!("{}|{}", a.iter().collect::<String>(), b.iter().collect::<String>())
        }

        fn line_start(&self) -> usize {
            self.text[..self.at].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1)
        }

        fn line_end(&self) -> usize {
            self.text[self.at..].iter().position(|c| *c == '\n').map_or(self.text.len(), |i| self.at + i)
        }

        fn drop_selection(&mut self) -> bool {
            let Some(mark) = self.mark.take() else { return false };
            let (a, b) = (mark.min(self.at), mark.max(self.at));
            self.text.drain(a..b);
            self.at = a;
            a != b
        }

        fn put(&mut self, s: &str) {
            for c in s.chars() {
                self.text.insert(self.at, c);
                self.at += 1;
            }
        }

        fn next(&self) -> Option<char> {
            self.text.get(self.at).copied()
        }

        fn roomy(&self) -> bool {
            self.next().map_or(true, |c| c.is_whitespace() || CLOSERS.contains(&c))
        }

        fn type_char(&mut self, c: char) {
            self.drop_selection();
            let before: String = self.text[self.line_start()..self.at].iter().collect();
            if self.list && self.signs_accept && !is_word(c) && !c.is_whitespace() {
                self.put("ACCEPTED");
            }
            self.list = c.is_alphabetic();
            let closer = match c {
                '(' => Some(')'),
                '[' => Some(']'),
                '{' => Some('}'),
                _ => None,
            };
            if let Some(closer) = closer {
                self.put(&c.to_string());
                if self.roomy() {
                    self.text.insert(self.at, closer);
                }
            } else if c == '"' || c == '\'' {
                let inside = before.matches(c).count() % 2 == 1;
                if self.next() == Some(c) {
                    self.at += 1;
                } else {
                    self.put(&c.to_string());
                    if !inside && !before.chars().last().is_some_and(is_word) && self.roomy() {
                        self.text.insert(self.at, c);
                    }
                }
            } else if CLOSERS.contains(&c) {
                if self.next() == Some(c) {
                    self.at += 1;
                } else {
                    self.put(&c.to_string());
                    if before.trim().is_empty() {
                        // It begins the line: indented the editor's way.
                        let start = self.line_start();
                        self.text.splice(start..self.at - 1, "\t\t\t".chars());
                        self.at = start + 4;
                    }
                }
            } else {
                self.put(&c.to_string());
            }
        }

        fn enter(&mut self) {
            self.drop_selection();
            if std::mem::take(&mut self.list) {
                self.put("ACCEPTED");
                return;
            }
            let start = self.line_start();
            let before: String = self.text[start..self.at].iter().collect();
            let indent = " ".repeat(before.len() - before.trim_start().len());
            let line = before.trim();
            if line.is_empty() {
                // A line of spaces alone loses them.
                self.text.drain(start..self.at);
                self.at = start;
            }
            if line.ends_with('{') {
                let closed = self.next() == Some('}');
                self.put(&format!("\n{indent}    "));
                let at = self.at;
                self.put(&format!("\n{indent}{}", if closed { "" } else { "}" }));
                self.at = at;
            } else if line.starts_with("/**") {
                self.put(&format!("\n{indent} * "));
                let at = self.at;
                self.put(&format!("\n{indent} */"));
                self.at = at;
            } else if line.starts_with('*') && !line.ends_with("*/") {
                self.put(&format!("\n{indent}* "));
            } else if line.ends_with(['(', '[', ':']) {
                self.put(&format!("\n{indent}    "));
            } else if line.is_empty() && self.strips && self.next().is_some_and(|c| c == ' ') {
                let spaces = self.text[self.at..].iter().take_while(|c| **c == ' ').count();
                self.text.drain(self.at..self.at + spaces);
                let above: String = self.text[..start].iter().collect();
                let model = above.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
                let own = model.len() - model.trim_start().len() + if model.trim_end().ends_with('{') { 4 } else { 0 };
                self.put(&format!("\n{}", " ".repeat(own)));
            } else if line.is_empty() && !self.signs_accept {
                // A JetBrains IDE, at the beginning of a line: what stands after the cursor goes
                // down as it is (the cursor before a line's text, behind spaces alone), and a
                // line that is all new gets spaces of its own, the cursor behind them.
                let rest = self.line_end() - self.at;
                let spaces = self.text[self.at..self.at + rest].iter().take_while(|c| **c == ' ').count();
                if rest == 0 {
                    self.put("\n    ");
                } else {
                    self.put("\n");
                    if spaces == rest {
                        self.at += spaces;
                    }
                }
            } else {
                self.put(&format!("\n{indent}"));
            }
        }

        fn select_to(&mut self, to: usize) {
            self.mark.get_or_insert(self.at);
            self.at = to;
        }

        fn press(&mut self, keys: &[Key]) {
            for k in keys {
                match k {
                    Key::Text(c) => self.type_char(*c),
                    Key::Tap(Nav::Enter) => self.enter(),
                    Key::Tap(Nav::Escape) => {
                        self.list = false;
                        self.mark = None;
                    }
                    Key::Tap(Nav::Backspace) => {
                        self.list = false;
                        if !self.drop_selection() && self.at > 0 {
                            let gone = self.text.remove(self.at - 1);
                            self.at -= 1;
                            let pair = matches!((gone, self.next()), ('(', Some(')')) | ('[', Some(']')) | ('{', Some('}')) | ('"', Some('"')) | ('\'', Some('\'')));
                            if pair {
                                self.text.remove(self.at);
                            }
                        }
                    }
                    Key::Tap(Nav::Delete) => {
                        if !self.drop_selection() && self.at < self.text.len() {
                            self.text.remove(self.at);
                        }
                    }
                    Key::Tap(Nav::Left) => {
                        assert!(self.mark.is_none(), "Left with something selected");
                        self.list = false;
                        self.at = self.at.saturating_sub(1);
                    }
                    Key::Tap(Nav::Right) => {
                        assert!(self.mark.is_none(), "Right with something selected");
                        self.list = false;
                        self.at = (self.at + 1).min(self.text.len());
                    }
                    Key::ShiftTap(Nav::Home) => {
                        // To the line's first sign; from there, or from a line of spaces, to its start.
                        let (start, end) = (self.line_start(), self.line_end());
                        let first = self.text[start..end].iter().position(|c| !c.is_whitespace()).map(|i| start + i);
                        let to = match first {
                            Some(first) if self.at != first => first,
                            _ => start,
                        };
                        self.select_to(to);
                    }
                    Key::ShiftTap(Nav::End) => self.select_to(self.line_end()),
                    Key::ShiftTap(Nav::Left) => self.select_to(self.at.saturating_sub(1)),
                    Key::Tap(Nav::Up) => {
                        assert!(self.mark.is_none(), "Up with something selected");
                        self.list = false;
                        let start = self.line_start();
                        if start > 0 {
                            let col = self.at - start;
                            let above = self.text[..start - 1].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
                            self.at = (above + col).min(start - 1);
                        }
                    }
                    other => panic!("not pressed in a code editor: {other:?}"),
                }
            }
        }
    }

    const JAVA: &str = "/**\n * Checks \"it\".\n */\npublic class A {\n\n  static int f(int[] a, String s) {\n    if (a.length != s.length()) {\n      return g(\n          a[0],\n          '}'\n      );\n    }\n    return 0;\n  }\n}";
    const PYTHON: &str = "def f(x):\n    \"\"\"Doc.\"\"\"\n    rows = [\n        (1, 'a'),\n    ]\n    return {k: v for k, v in rows}\n\nprint(f(2))\n";

    #[test]
    fn a_meddling_editor_ends_up_with_exactly_the_code() {
        for profile in [Profile::Code, Profile::Jet] {
            for code in [JAVA, PYTHON, "one line", "\nstarts with a break", "a {\n}\n\n\n"] {
                for (before, after) in [("", ""), ("top\n", "\nbottom"), ("say ", " end\nbottom")] {
                    for unit in [Unit::Char, Unit::Word, Unit::Line, Unit::All] {
                        let s = steps(code);
                        let mut editor = Smart::new(before, after, profile);
                        let (mut pos, mut laid) = (0, false);
                        while pos < s.len() {
                            let to = advance(&s, pos, unit);
                            editor.press(&forward_range(&s, pos, to, profile, &mut laid));
                            pos = to;
                        }
                        assert_eq!(editor.page(), format!("{before}{code}|{after}"), "{unit:?}");
                        assert!(!laid);
                    }
                }
            }
        }
    }

    #[test]
    fn taken_back_step_by_step_nothing_is_left() {
        for profile in [Profile::Code, Profile::Jet] {
            for code in [JAVA, PYTHON, "\nstarts with a break"] {
                let s = steps(code);
                for typed in 1..=s.len() {
                    let mut editor = Smart::new("top\n", "\nbottom", profile);
                    let mut laid = false;
                    editor.press(&forward_range(&s, 0, typed, profile, &mut laid));
                    for pos in (0..typed).rev() {
                        let mut keys = Vec::new();
                        backward(&s[pos], pos == 0, profile, &mut laid, &mut keys);
                        editor.press(&keys);
                    }
                    // (In a JetBrains IDE, spaces the IDE itself put on the empty line under the code
                    // may be left behind the cursor: nothing to be seen, and gone when it saves.)
                    let page = if profile == Profile::Jet { editor.page().replace("|    \n", "|\n") } else { editor.page() };
                    assert_eq!(page, "top\n|\nbottom", "{typed} steps of {code:?}");
                    assert!(!laid);
                }
            }
        }
    }

    #[test]
    fn taken_back_and_typed_again() {
        for profile in [Profile::Code, Profile::Jet] {
            let s = steps(JAVA);
            for (typed, back) in [(40, 15), (90, 60), (140, 139), (s.len(), 100)] {
                let mut editor = Smart::new("", "", profile);
                let mut laid = false;
                editor.press(&forward_range(&s, 0, typed, profile, &mut laid));
                for pos in (typed - back..typed).rev() {
                    let mut keys = Vec::new();
                    backward(&s[pos], pos == 0, profile, &mut laid, &mut keys);
                    editor.press(&keys);
                }
                editor.press(&forward_range(&s, typed - back, s.len(), profile, &mut laid));
                assert_eq!(editor.page(), format!("{JAVA}|"), "{typed} typed, {back} back");
            }
        }
    }

    #[test]
    fn lines_missing_in_the_middle_are_put_in_above_what_follows() {
        for profile in [Profile::Code, Profile::Jet] {
            // The second and third line are gone; the cursor is at the beginning of the fourth.
            let code = "a {\n  b(\n    c);\n  d\n}\ne";
            let s = steps(code);
            let (from, last) = (3, 10); // the break after "a {", and the break before "  d"
            assert!(matches!((&s[from], &s[last]), (Step::Newline { .. }, Step::Newline { .. })));
            let mut editor = Smart::new("a {\n", "  d\n}\n\nmine", profile);
            let mut laid = false;
            let mut keys = Vec::new();
            arrive(&s[from], profile, &mut laid, &mut keys);
            keys.extend(forward_range(&s, from + 1, last, profile, &mut laid));
            leave(&s[last], profile, &mut laid, &mut keys);
            editor.press(&keys);
            assert_eq!(editor.page(), "a {\n  b(\n    c);\n|  d\n}\n\nmine");
        }
        // As the session does it in a code editor, which may take the spaces before the line
        // that follows when Enter is pressed right before them (FlowOra): that line is not
        // touched. With an editor that leaves them alone it comes to the same.
        let code = "a {\n  b(\n    c);\n  d\n}\ne";
        let s = steps(code);
        for strips in [true, false] {
            let mut editor = Smart::new("a {\n", "  d\n}\n\nmine", Profile::Code);
            editor.strips = strips;
            let mut laid = false;
            let mut keys = Vec::new();
            arrive_over(&s[3], Profile::Code, &mut laid, true, &mut keys);
            keys.extend(forward_range_over(&s, 4, 10, Profile::Code, &mut laid, true));
            leave(&s[10], Profile::Code, &mut laid, &mut keys);
            editor.press(&keys);
            assert_eq!(editor.page(), "a {\n  b(\n    c);\n|  d\n}\n\nmine", "strips {strips}");
            // The first lines of the code missing, above a line that is indented.
            let mut editor = Smart::new("", "  d\n}\n\nmine", Profile::Code);
            editor.strips = strips;
            let (mut laid, mut keys) = (true, Vec::new());
            assert!(open_above(Profile::Code, &mut keys));
            keys.extend(forward_range_over(&s, 0, 10, Profile::Code, &mut laid, true));
            leave(&s[10], Profile::Code, &mut laid, &mut keys);
            editor.press(&keys);
            assert_eq!(editor.page(), "a {\n  b(\n    c);\n|  d\n}\n\nmine", "the beginning, strips {strips}");
        }
        // (The old way, to show what the editor does: the spaces before "d" are lost.)
        let mut editor = Smart::new("a {\n", "  d\n}\n\nmine", Profile::Code);
        editor.strips = true;
        let (mut laid, mut keys) = (false, Vec::new());
        arrive(&s[3], Profile::Code, &mut laid, &mut keys);
        editor.press(&keys);
        assert!(!editor.page().contains("\n  d\n"), "{}", editor.page());
    }

    #[test]
    fn where_no_line_was_laid_one_is_made() {
        for profile in [Profile::Code, Profile::Jet] {
            // Typing goes on at a place the user pointed at: nothing is known of a line under it.
            let s = steps("a(\n  b\n)");
            let mut editor = Smart::new("a(", ")", profile);
            let mut laid = false;
            editor.press(&forward_range(&s, 2, s.len(), profile, &mut laid));
            assert_eq!(editor.page(), "a(\n  b\n)|");
        }
    }
}
