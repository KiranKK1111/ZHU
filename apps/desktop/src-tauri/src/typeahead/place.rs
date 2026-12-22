//! Where typing stands, worked out from the editor's own text. Without Windows: tested below.
//!
//! ZHU remembers the page as it was when typing began (the text before and after the cursor), and
//! knows the code. What the page shows now, around the cursor, then says where typing goes on:
//!
//!   * The page as it began, or an empty one: the user deleted everything. From the beginning.
//!   * A start of the code stands before the cursor: from its end.
//!   * The same, with more of the code already standing after the cursor: what is missing between
//!     the two is typed, and then typing goes on behind what is there.
//!   * The user changed something further up, by hand: the code just before the cursor still says
//!     where it is, when enough of it is there to be sure.
//!   * Anything else is `Lost`: typing somewhere on a guess would spoil the user's text, so nothing
//!     is typed and the user is told.
//!
//! An editor may give only the lines around the cursor; then those are compared. And some (VS Code
//! and the editors made from it) do not give their text at all, but say in their status bar which
//! line and column the cursor is in, and how many characters are selected (`Spot`). Knowing the
//! code and where it began, that says as much.

/// The text around the cursor (around the selection, if there is one).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub before: Vec<char>,
    pub after: Vec<char>,
}

/// Line breaks as "\n" and no-break spaces as spaces, as in the code.
pub fn normalize(text: &str) -> Vec<char> {
    text.replace("\r\n", "\n").replace('\r', "\n").chars().map(|c| if c == '\u{00A0}' { ' ' } else { c }).collect()
}

impl Page {
    pub fn new(before: &str, after: &str) -> Page {
        Page { before: normalize(before), after: normalize(after) }
    }
}

/// Places in the code, in characters from its beginning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Go on from `at`. `blank`: the cursor's line holds only spaces that are not the code's (an
    /// emptied line); they are to be replaced.
    On { at: usize, blank: bool },
    /// Nothing is missing at the cursor: the code goes on after it for `over` characters, up to `at`.
    Behind { at: usize, over: usize },
    /// Between `at` and `until` something is missing; after it `over` characters are there.
    Missing { at: usize, until: usize, over: usize, blank: bool },
    /// A piece is missing at `at`, inside its line: what stands after the cursor on that line is
    /// the code's own (in a picture it is not told to the letter how much of it; the rest of the
    /// line is taken away and typed again), and what follows further down is looked at after.
    Inline { at: usize },
    /// The cursor is `back` characters behind the end of the code at `at`, with nothing missing:
    /// behind closers an editor put there, or on the empty line ZHU keeps under the code in a
    /// code editor (plan.rs), where a click below the text puts it. `under`: on that line.
    Past { at: usize, back: usize, under: bool },
    Lost,
}

/// This many characters in a row that are not spaces are taken as proof of a place.
const PROOF: usize = 12;
/// Part of a page (the editor gave only the lines around the cursor) must be at least this long.
const PART: usize = 40;

/// How many characters at the end of `text` are the end of `base` + `code`.
fn common_tail(text: &[char], base: &[char], code: &[char]) -> usize {
    text.iter().rev().zip(code.iter().rev().chain(base.iter().rev())).take_while(|(a, b)| a == b).count()
}

fn is_blank(text: &[char]) -> bool {
    text.iter().all(|c| c.is_whitespace())
}

/// Whether `text` is `base` + `code`, or a long enough end of it (or the other way round).
fn agrees(text: &[char], base: &[char], code: &[char]) -> bool {
    let whole = base.len() + code.len();
    let same = common_tail(text, base, code);
    (same == whole && same == text.len()) || (same >= PART && (same == whole || same == text.len()))
}

/// The page shows what was typed (all of it, or all but the last few pieces, which may still be on
/// their way): this editor's text can be gone by.
pub fn shows_typing(page: &Page, base: &Page, code: &[char], typed: usize) -> bool {
    (typed.saturating_sub(80).max(1)..=typed).rev().any(|at| agrees(&page.before, &base.before, &code[..at]))
}

/// The place in the code whose end `text` ends with, and how much of it matches.
fn place_before(text: &[char], base: &[char], code: &[char], typed: usize) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for at in 0..=code.len() {
        let same = common_tail(text, base, &code[..at]);
        let whole = base.len() + at;
        if same == whole && same == text.len() {
            return Some((at, usize::MAX));
        }
        let better = match best {
            None => true,
            Some((b, s)) => same > s || (same == s && at.abs_diff(typed) < b.abs_diff(typed)),
        };
        if !better {
            continue;
        }
        let matching = &text[text.len() - same..];
        // All of the code up to here stands before the cursor, and begins a line there (or is
        // exactly what was typed): also proof when it is short.
        let begins = at > 0 && same >= at && (at == typed || at == text.len() || text[text.len() - at - 1] == '\n');
        let sure = agrees(text, base, &code[..at]) || matching.iter().filter(|c| !c.is_whitespace()).count() >= PROOF || begins;
        if sure {
            best = Some((at, same));
        }
    }
    best
}

/// Finds the place. `typed`: where typing stood by ZHU's own count; `reached`: the furthest place
/// the page may already hold code up to; `base`: the page when typing began, if known. `whole`: the
/// editor gives all of its text, so what is not in `page` is not there.
pub fn find(page: &Page, base: Option<&Page>, code: &[char], typed: usize, reached: usize, whole: bool) -> Place {
    let empty = Page::default();
    let start = base.unwrap_or(&empty);
    let text = &page.before[..];
    // The cursor's line, when it holds only spaces.
    let line = text.iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
    let spaces = line < text.len() && is_blank(&text[line..]);

    let exact = place_before(text, &start.before, code, typed);
    let (at, blank) = if let Some((at, usize::MAX)) = exact {
        (at, false)
    } else if is_blank(text) || (text.starts_with(&start.before) && is_blank(&text[start.before.len()..])) {
        // Nothing but empty space where the code was.
        (0, spaces)
    } else {
        let without = if spaces { place_before(&text[..line], &start.before, code, typed) } else { None };
        match (exact, without) {
            (Some((at, same)), Some((_, less))) if same >= less => (at, false),
            (_, Some((at, _))) => (at, true),
            (Some((at, _)), None) => (at, false),
            (None, None) => return Place::Lost,
        }
    };
    if at >= reached {
        return Place::On { at, blank };
    }

    // Part of the code was typed beyond this place: is it still there, after the cursor?
    let theirs = match page.after.strip_suffix(&start.after[..]) {
        Some(rest) => rest,
        None if whole => &page.after[..],
        // Only some lines, and not up to where the user's own text begins.
        None => {
            let next = &code[at..reached];
            let n = next.len().min(PROOF);
            return if page.after.starts_with(&next[..n]) { Place::Lost } else { Place::On { at, blank } };
        }
    };
    if is_blank(theirs) {
        return Place::On { at, blank };
    }
    // As it stands, or without the empty line ZHU keeps under the code in a code editor (plan.rs).
    for theirs in [Some(theirs), theirs.strip_suffix(&['\n'])].into_iter().flatten() {
        let over = theirs.len();
        if over == 0 || over > reached - at {
            continue;
        }
        let last = reached - over;
        let fits = |from: usize| code[from..from + over] == *theirs;
        if let Some(until) = std::iter::once(last).chain(at..last).find(|from| fits(*from)) {
            return if until == at && !blank {
                Place::Behind { at: until + over, over }
            } else {
                Place::Missing { at, until, over, blank }
            };
        }
    }
    // Brackets and quotes a code editor closed by itself are not the user's text.
    if theirs.iter().all(|c| c.is_whitespace() || ")]}>\"'`".contains(*c)) {
        return Place::On { at, blank };
    }
    Place::Lost
}

/// For what a program made from a browser tells of its page, which leaves empty lines out: all of
/// the code up to `reached` still stands there, with the cursor somewhere inside it (the user
/// only moved it). Compared without the line breaks. Returns how many characters the cursor is
/// before the end of the code, at most; where it lands after going there is to be looked at again.
pub fn find_moved(page: &Page, base: Option<&Page>, code: &[char], reached: usize) -> Option<usize> {
    let empty = Page::default();
    let start = base.unwrap_or(&empty);
    let solid = |text: &[char]| -> Vec<char> { text.iter().copied().filter(|c| *c != '\n').collect() };
    let (before, after, typed) = (solid(&page.before), solid(&page.after), solid(&code[..reached]));
    let before = before.strip_prefix(&solid(&start.before)[..])?;
    let after = after.strip_suffix(&solid(&start.after)[..])?;
    if after.is_empty() || !typed.starts_with(before) || typed[before.len()..] != *after {
        return None;
    }
    // The last place in the code with that much of it before: past the line breaks there.
    let mut count = 0;
    let mut at = 0;
    for (i, c) in code[..reached].iter().enumerate() {
        if count == before.len() && *c != '\n' {
            break;
        }
        count += usize::from(*c != '\n');
        at = i + 1;
    }
    (at < reached).then_some(reached - at)
}

/// Where the cursor is, as an editor's status bar says it ("Ln 12, Col 5 (30 selected)"), from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub line: usize,
    pub col: usize,
    pub selected: usize,
}

/// Reads a status bar's text, in any language: line, column, and how many are selected. None for
/// several cursors ("2 selections (30 characters selected)").
pub fn parse_spot(text: &str) -> Option<Spot> {
    let (place, selected) = text.split_once('(').map_or((text, None), |(a, b)| (a, Some(b)));
    let numbers = |s: &str| -> Vec<usize> { s.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect() };
    let [line, col] = numbers(place)[..] else { return None };
    let selected = match selected.map(numbers).as_deref() {
        None => 0,
        Some([n]) => *n,
        Some(_) => return None,
    };
    (line > 0 && col > 0).then_some(Spot { line, col, selected })
}

/// The line and column after one more character, as editors count them (a tab goes to the next stop).
fn after(c: char, (line, col): (usize, usize), tab: usize) -> (usize, usize) {
    match c {
        '\n' => (line + 1, 1),
        '\t' => (line, col + tab - (col - 1) % tab),
        _ => (line, col + 1),
    }
}

/// The line and column at a place in the code, when it began at `start`.
pub fn spot_of(code: &[char], at: usize, start: (usize, usize), tab: usize) -> (usize, usize) {
    code[..at].iter().fold(start, |spot, c| after(*c, spot, tab))
}

/// The place in the code at this line and column, when it began at `start`.
pub fn place_at(code: &[char], spot: (usize, usize), start: (usize, usize), tab: usize) -> Option<usize> {
    let mut here = start;
    for (at, c) in code.iter().enumerate() {
        if here == spot {
            return Some(at);
        }
        if here > spot {
            return None;
        }
        here = after(*c, here, tab);
    }
    (here == spot).then_some(code.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "fn main() {\n    let a = 1;\n    let b = 2;\n    show(a + b);\n}";

    fn code() -> Vec<char> {
        CODE.chars().collect()
    }

    fn at(part: &str) -> usize {
        CODE.find(part).unwrap()
    }

    /// Everything typed up to `reached`, the page now as given, on a page that began as `base`.
    fn look(before: &str, after: &str, base: (&str, &str), reached: usize) -> Place {
        find(&Page::new(before, after), Some(&Page::new(base.0, base.1)), &code(), reached, reached, true)
    }

    #[test]
    fn everything_deleted_begins_again() {
        let n = at("show");
        assert_eq!(look("", "", ("", ""), n), Place::On { at: 0, blank: false });
        assert_eq!(look("notes\r\n", "end", ("notes\r\n", "end"), n), Place::On { at: 0, blank: false });
        // Line breaks or spaces left over, or the user's own text deleted too.
        assert_eq!(look("\r\n\r\n", "", ("", ""), n), Place::On { at: 0, blank: false });
        assert_eq!(look("\r\n    ", "", ("", ""), n), Place::On { at: 0, blank: true });
        assert_eq!(look("", "", ("notes\r\n", ""), n), Place::On { at: 0, blank: false });
    }

    #[test]
    fn part_deleted_goes_on_from_what_is_left() {
        let n = at("show");
        assert_eq!(look("fn main() {\r\n    let a", "", ("", ""), n), Place::On { at: at(" = 1"), blank: false });
        assert_eq!(look("x\nfn", "", ("x\n", ""), n), Place::On { at: 2, blank: false });
        assert_eq!(look("f", "", ("", ""), n), Place::On { at: 1, blank: false });
        // An emptied line with other spaces than the code's.
        assert_eq!(look("fn main() {\n    let a = 1;\n  ", "", ("", ""), n), Place::On { at: at("    let b") + 2, blank: false });
        assert_eq!(look("fn main() {\n    let a = 1;\n       ", "", ("", ""), n), Place::On { at: at("    let b"), blank: true });
    }

    #[test]
    fn a_hole_in_the_middle_is_filled() {
        let n = CODE.len() - 2;
        let rest = "    show(a + b);";
        assert_eq!(
            look("fn main() {\n", rest, ("", ""), n),
            Place::Missing { at: at("    let a"), until: at("    show"), over: rest.len(), blank: false }
        );
        // With the user's own text after the code.
        assert_eq!(
            look("top\nfn main() {\n", &format!("{rest}\nbottom"), ("top\n", "\nbottom"), n),
            Place::Missing { at: at("    let a"), until: at("    show"), over: rest.len(), blank: false }
        );
    }

    #[test]
    fn the_cursor_back_in_the_code_goes_behind_what_is_there() {
        let n = at("show");
        let k = at("let b");
        assert_eq!(look(&CODE[..k], &CODE[k..n], ("", ""), n), Place::Behind { at: n, over: n - k });
        assert_eq!(look("", &CODE[..n], ("", ""), n), Place::Behind { at: n, over: n });
        // With the empty line a code editor gets under the code, which is nobody's text.
        assert_eq!(look(&CODE[..k], &format!("{}\nbottom", &CODE[k..n - 4]), ("", "bottom"), n - 4), Place::Behind { at: n - 4, over: n - 4 - k });
        assert_eq!(look("", &format!("{}\n", &CODE[k..n - 4]), ("", ""), n - 4), Place::Missing { at: 0, until: k, over: n - 4 - k, blank: false });
    }

    #[test]
    fn a_page_told_without_its_empty_lines() {
        let code: Vec<char> = "a = 1;\n\nb = 2;\n\n\nc = 3;".chars().collect();
        let n = code.len();
        let told = |before: &str, after: &str| find_moved(&Page::new(before, after), Some(&Page::new("top\n", "\n")), &code, n);
        // The cursor at the very beginning, in the middle of a line, and after an empty line.
        assert_eq!(told("top\n", "a = 1;\nb = 2;\nc = 3;\n\n"), Some(n));
        assert_eq!(told("top\na = 1;\nb ", "= 2;\nc = 3;\n"), Some(n - 10));
        assert_eq!(told("top\na = 1;\n", "b = 2;\nc = 3;\n"), Some(n - 8));
        // At the end there is nowhere to go; and something missing or changed is not "only moved".
        assert_eq!(told("top\na = 1;\nb = 2;\nc = 3;", "\n"), None);
        assert_eq!(told("top\na = 1;\n", "c = 3;\n"), None);
        assert_eq!(told("top\na = 1;\n", "b = 2;\nc = 4;\n"), None);
    }

    #[test]
    fn changes_further_up_do_not_matter() {
        let n = at("show");
        // A name changed by hand, text added above.
        assert_eq!(look("fn start() {\n    let a = 1;\n    let b = 2;\n    ", "", ("", ""), n), Place::On { at: n, blank: false });
        assert_eq!(look("// mine\nfn main() {\n    let a", "", ("", ""), n), Place::On { at: at(" = 1"), blank: false });
    }

    #[test]
    fn no_guessing() {
        let n = at("show");
        // The user's own words before the cursor; one letter that happens to fit is no proof.
        assert_eq!(look("fn main() {\n    let a = 1;\n    // my own of", "", ("", ""), n), Place::Lost);
        // Other text than the code's after the cursor, where the code had been.
        assert_eq!(look("fn main() {\n", "    changed(it);", ("", ""), n), Place::Lost);
        // Closers a code editor put there are not that.
        assert_eq!(look("fn main(", ")", ("", ""), n), Place::Behind { at: at(" {"), over: 1 });
        assert_eq!(look("fn main() {\n    let a = 1;\n    let b", "}", ("", ""), n), Place::On { at: at(" = 2"), blank: false });
    }

    #[test]
    fn only_the_lines_around_the_cursor() {
        let long: String = (0..200).map(|i| format!("line number {i}\n")).collect();
        let code: Vec<char> = long.chars().collect();
        let upto = |i: usize| long.find(&format!("line number {i}\n")).unwrap();
        let typed = upto(180);
        let window = |from: usize, to: usize| Page::new(&long[upto(from)..upto(to)], "");
        let base = Page::default();
        assert!(shows_typing(&window(100, 180), &base, &code, typed));
        // Lines 150 to 179 deleted.
        assert_eq!(find(&window(90, 150), Some(&base), &code, typed, typed, false), Place::On { at: upto(150), blank: false });
        // More of the code after the cursor than the editor shows: not for guessing.
        let cut = Page::new(&long[upto(90)..upto(100)], &long[upto(100)..upto(150)]);
        assert_eq!(find(&cut, Some(&Page::new("", "own text")), &code, typed, typed, false), Place::Lost);
    }

    #[test]
    fn line_and_column() {
        assert_eq!(parse_spot("Ln 60, Col 29"), Some(Spot { line: 60, col: 29, selected: 0 }));
        assert_eq!(parse_spot("Zeile 53, Spalte 1 (58 ausgew\u{e4}hlt)"), Some(Spot { line: 53, col: 1, selected: 58 }));
        assert_eq!(parse_spot("2 selections (30 characters selected)"), None);
        assert_eq!(parse_spot("UTF-8"), None);
        let code: Vec<char> = "a {\n\tb\n}".chars().collect();
        for at in 0..=code.len() {
            let spot = spot_of(&code, at, (7, 3), 4);
            assert_eq!(place_at(&code, spot, (7, 3), 4), Some(at));
        }
        assert_eq!(spot_of(&code, 5, (7, 3), 4), (8, 5));
        assert_eq!(place_at(&code, (8, 3), (7, 3), 4), None);
        assert_eq!(place_at(&code, (6, 1), (7, 3), 4), None);
        assert_eq!(place_at(&code, (9, 9), (7, 3), 4), None);
    }

    #[test]
    fn an_editor_that_shows_nothing_is_not_gone_by() {
        let base = Page::default();
        assert!(!shows_typing(&Page::default(), &base, &code(), 20));
        assert!(!shows_typing(&Page::new("something else entirely, long enough to count as part", ""), &base, &code(), 20));
        assert!(shows_typing(&Page::new("fn mai", ""), &base, &code(), 8));
    }
}
