//! Where typing stands, worked out from a picture of the editor's window. Without Windows: tested
//! below.
//!
//! Many editors give other programs neither their text nor the cursor's line and column (the
//! JetBrains IDEs, Sublime Text, and most that draw their own page). But every editor shows the
//! code on the screen. So ZHU takes a picture of the editor's window (win.rs), lets Windows read
//! the words in it, and compares them with the code it is typing, which it knows letter for letter:
//!
//!   * Reading a picture gets letters wrong ("str1" comes out as "strl") and leaves signs and whole
//!     words out. That does not matter here: the words are only used to find which line of the
//!     code stands in which row of the picture. A row counts when most of its letters fit.
//!   * Where exactly the cursor is in its line is measured, not read: code is shown in letters of
//!     one width, so from the rows that fit, the width of a letter and the left edge of the text
//!     are known, and the cursor's column follows from where it is in the picture.
//!   * Whether something stands in a place at all (after the cursor, in the rows below) is asked of
//!     the picture itself: is anything drawn there.
//!
//! From this: the place in the code the cursor is at, and whether the code goes on after it. When
//! that cannot be told for sure, the answer is `Unsure` and nothing is typed (session.rs).

use std::collections::HashMap;

use super::place::Place;

/// A word Windows read in the picture, and where (in the picture's pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The text cursor in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub x: f32,
    pub top: f32,
    pub height: f32,
}

impl Caret {
    fn mid(&self) -> f32 {
        self.top + self.height / 2.0
    }
}

/// One look at the editor: the words, the cursor if it was found, and the picture to ask whether
/// anything is drawn in a place (`ink`: the first and last column drawn on between `left` and
/// `right`, in the rows `top` to `bottom`).
pub struct View<'a> {
    pub words: &'a [Word],
    pub caret: Option<Caret>,
    pub height: f32,
    pub ink: &'a dyn Fn(f32, f32, f32, f32) -> Option<(f32, f32)>,
}

/// What stood around the cursor: to know the place where typing began when it is seen again with
/// none of the code left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Around {
    above: Vec<Vec<char>>,
    lead: Vec<char>,
    trail: Vec<char>,
    below: Vec<Vec<char>>,
    x: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    At(Place),
    /// Not to be told for sure, and why (for the log).
    Unsure(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub seen: Seen,
    pub around: Option<Around>,
    /// The width of a letter, when it could be measured well.
    pub cell: Option<f32>,
}

/// What ZHU knows when it looks.
pub struct Known<'a> {
    pub code: &'a [char],
    /// The furthest place the page may hold code up to.
    pub reached: usize,
    /// The user took text away since the last look (else all of it must still be there).
    pub edited: bool,
    /// The user put the cursor somewhere since the last look (a click, a shortcut, a selection).
    /// Else it is still at the end of what is left of the code.
    pub moved: bool,
    /// Where typing stands by ZHU's own count, when the user did nothing but pause.
    pub expect: Option<usize>,
    pub base: Option<&'a Around>,
    pub cell: Option<f32>,
    /// Where the cursor is by the editor's own line and column, in an editor that says so: the
    /// picture is then only asked what stands after it.
    pub spot: Option<usize>,
}

/// How wide a tab is taken to be.
const TAB: usize = 4;

/// A letter or digit as it is compared: reading a picture mixes up l, I and 1, and O and 0.
fn fold(c: char) -> Option<char> {
    if !c.is_alphanumeric() {
        return None;
    }
    Some(match c.to_ascii_lowercase() {
        '1' | 'l' | 'i' => 'l',
        '0' | 'o' => 'o',
        c => c,
    })
}

/// A letter in the picture.
#[derive(Clone, Copy, Debug)]
struct Glyph {
    c: char,
    left: f32,
    right: f32,
    /// The first character of its word: its left edge is exact.
    lead: bool,
}

impl Glyph {
    fn mid(&self) -> f32 {
        (self.left + self.right) / 2.0
    }
}

/// A row of the picture: its letters from left to right.
#[derive(Clone, Debug)]
struct Row {
    top: f32,
    bottom: f32,
    glyphs: Vec<Glyph>,
}

impl Row {
    fn mid(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
}

fn median(values: &mut [f32]) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    Some(values[values.len() / 2])
}

fn rows(words: &[Word]) -> Vec<Row> {
    let Some(height) = median(&mut words.iter().map(|w| w.h).collect::<Vec<_>>()) else { return Vec::new() };
    let near = 0.45 * height;
    let mut order: Vec<&Word> = words.iter().filter(|w| w.w > 0.0 && !w.text.is_empty()).collect();
    order.sort_by(|a, b| (a.y + a.h / 2.0).total_cmp(&(b.y + b.h / 2.0)));
    let mut groups: Vec<(f32, Vec<&Word>)> = Vec::new();
    for word in order {
        let mid = word.y + word.h / 2.0;
        match groups.last_mut() {
            Some((at, group)) if (mid - *at).abs() <= near => {
                *at = (*at * group.len() as f32 + mid) / (group.len() + 1) as f32;
                group.push(word);
            }
            _ => groups.push((mid, vec![word])),
        }
    }
    groups
        .into_iter()
        .map(|(_, mut group)| {
            group.sort_by(|a, b| a.x.total_cmp(&b.x));
            let mut glyphs = Vec::new();
            for word in &group {
                let n = word.text.chars().count() as f32;
                for (j, c) in word.text.chars().enumerate() {
                    if let Some(c) = fold(c) {
                        glyphs.push(Glyph { c, left: word.x + j as f32 * word.w / n, right: word.x + (j + 1) as f32 * word.w / n, lead: j == 0 });
                    }
                }
            }
            let top = group.iter().map(|w| w.y).fold(f32::MAX, f32::min);
            let bottom = group.iter().map(|w| w.y + w.h).fold(f32::MIN, f32::max);
            Row { top, bottom, glyphs }
        })
        .collect()
}

/// A line of the code, as far as it was typed.
struct Line {
    start: usize,
    text: Vec<char>,
    /// For each column, the character there and its place in `text` (None inside a tab).
    cells: Vec<Option<(usize, char)>>,
    /// Its letters and digits, and where each is in `text`.
    sk: Vec<char>,
    at: Vec<usize>,
}

impl Line {
    fn new(start: usize, text: &[char]) -> Line {
        let mut cells = Vec::new();
        let (mut sk, mut at) = (Vec::new(), Vec::new());
        for (i, c) in text.iter().enumerate() {
            cells.push(Some((i, *c)));
            if *c == '\t' {
                while cells.len() % TAB != 0 {
                    cells.push(None);
                }
            }
            if let Some(f) = fold(*c) {
                sk.push(f);
                at.push(i);
            }
        }
        Line { start, text: text.to_vec(), cells, sk, at }
    }

    fn cols(&self) -> usize {
        self.cells.len()
    }

    fn col_of(&self, index: usize) -> usize {
        self.cells.iter().position(|c| c.is_some_and(|(i, _)| i == index)).unwrap_or(self.cells.len())
    }

    /// The place in the line at the left edge of a column.
    fn index_at(&self, col: usize) -> Option<usize> {
        if col == self.cells.len() {
            return Some(self.text.len());
        }
        self.cells.get(col).copied().flatten().map(|(i, _)| i)
    }

    fn drawn(&self, col: usize) -> bool {
        self.cells.get(col).copied().flatten().is_some_and(|(_, c)| !c.is_whitespace())
    }

    /// The first and one past the last column that shows something, between two columns.
    fn extent(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let to = to.min(self.cols());
        let first = (from..to).find(|c| self.drawn(*c))?;
        let last = (from..to).rev().find(|c| self.drawn(*c))?;
        Some((first, last + 1))
    }

    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn letters(&self, from: usize, to: usize) -> usize {
        (from..to.min(self.cols())).filter(|c| self.cells[*c].is_some_and(|(_, ch)| fold(ch).is_some())).count()
    }

    fn blank(&self) -> bool {
        self.text.iter().all(|c| c.is_whitespace())
    }
}

fn lines(code: &[char], reached: usize) -> Vec<Line> {
    let typed = &code[..reached.min(code.len())];
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in typed.iter().enumerate() {
        if *c == '\n' {
            out.push(Line::new(start, &typed[start..i]));
            start = i + 1;
        }
    }
    out.push(Line::new(start, &typed[start..]));
    out
}

/// How many letters may be wrong for a line to count as found in a row. None: too short to tell.
fn allowed(letters: usize) -> Option<usize> {
    match letters {
        0..=3 => None,
        4..=5 => Some(0),
        6..=9 => Some(1),
        n => Some(n / 5),
    }
}

/// Where `pat` stands in `text`, with as few letters wrong as can be: how many are wrong, and the
/// letters that are the same in both (place in `pat`, place in `text`).
fn align(pat: &[char], text: &[char]) -> (usize, Vec<(usize, usize)>) {
    let (n, m) = (pat.len(), text.len());
    let mut d = vec![0u16; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in 1..=n {
        d[at(i, 0)] = i as u16;
        for j in 1..=m {
            let same = d[at(i - 1, j - 1)] + u16::from(pat[i - 1] != text[j - 1]);
            d[at(i, j)] = same.min(d[at(i - 1, j)] + 1).min(d[at(i, j - 1)] + 1);
        }
    }
    let mut j = (0..=m).min_by_key(|j| d[at(n, *j)]).unwrap_or(0);
    let wrong = d[at(n, j)] as usize;
    let (mut i, mut pairs) = (n, Vec::new());
    while i > 0 {
        if j > 0 && d[at(i, j)] == d[at(i - 1, j - 1)] + u16::from(pat[i - 1] != text[j - 1]) {
            if pat[i - 1] == text[j - 1] {
                pairs.push((i - 1, j - 1));
            }
            i -= 1;
            j -= 1;
        } else if d[at(i, j)] == d[at(i - 1, j)] + 1 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    pairs.reverse();
    (wrong, pairs)
}

/// How many letters two texts differ in.
fn differ(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            cur.push((prev[j] + usize::from(x != y)).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

fn alike(a: &[char], b: &[char]) -> bool {
    differ(a, b) <= (a.len().max(b.len()) / 5).max(usize::from(a.len().min(b.len()) >= 4))
}

/// A line of the code found in a row of the picture.
#[derive(Clone, Debug)]
struct Anchor {
    k: usize,
    r: usize,
    weight: usize,
    pairs: Vec<(usize, usize)>,
}

fn anchors(rows: &[Row], lines: &[Line]) -> Vec<Anchor> {
    let count = |text: &mut dyn Iterator<Item = char>| {
        let mut n: HashMap<char, usize> = HashMap::new();
        for c in text {
            *n.entry(c).or_default() += 1;
        }
        n
    };
    let in_rows: Vec<(Vec<char>, HashMap<char, usize>)> =
        rows.iter().map(|r| (r.glyphs.iter().map(|g| g.c).collect(), count(&mut r.glyphs.iter().map(|g| g.c)))).collect();
    let mut out = Vec::new();
    for (k, line) in lines.iter().enumerate() {
        let Some(allow) = allowed(line.sk.len()) else { continue };
        let need = count(&mut line.sk.iter().copied());
        for (r, (text, have)) in in_rows.iter().enumerate() {
            // Letters the row does not have at all are wrong in any case.
            let short: usize = need.iter().map(|(c, n)| n.saturating_sub(have.get(c).copied().unwrap_or(0))).sum();
            if short > allow {
                continue;
            }
            let (wrong, pairs) = align(&line.sk, text);
            if wrong <= allow {
                out.push(Anchor { k, r, weight: line.sk.len() - wrong, pairs });
            }
        }
    }
    out
}

/// The rows of the code on the screen: line `k` is at `y0 + k * pitch`.
#[derive(Clone, Debug)]
struct Run {
    y0: f32,
    pitch: f32,
    anchors: Vec<Anchor>,
}

impl Run {
    fn y(&self, k: usize) -> f32 {
        self.y0 + k as f32 * self.pitch
    }

    fn has(&self, k: usize) -> bool {
        self.anchors.iter().any(|a| a.k == k)
    }
}

fn runs(found: Vec<Anchor>, rows: &[Row], hint: f32) -> Vec<Run> {
    // How far apart rows are: first roughly, from lines close to each other (where lines are
    // missing in between, lines far apart say something else), then from all pairs that agree
    // with that, which is exact.
    let mut steps: Vec<(usize, f32)> = Vec::new();
    for a in &found {
        for b in &found {
            if b.k > a.k && b.r > a.r {
                steps.push((b.k - a.k, (rows[b.r].mid() - rows[a.r].mid()) / (b.k - a.k) as f32));
            }
        }
    }
    let mut near: Vec<f32> = steps.iter().filter(|s| s.0 <= 3).map(|s| s.1).collect();
    let rough = if near.len() >= 3 {
        median(&mut near)
    } else {
        // Few lines to go by (a few typed, or few read). Lines next to each other have the least
        // room for a hole between them, so theirs is the distance, if there are any; lines far
        // apart on either side of a hole agree with each other on a distance that is too small.
        // Else the distance most pairs agree on, and among equals that of the lines closest to
        // each other. Never one much smaller than the cursor is tall: no row is (the cursor
        // is measured a little taller than the row in some editors: 26 to 23 in VS Code).
        let fits = |step: f32| step >= 0.8 * hint && step <= 3.0 * hint;
        let support = |step: f32| steps.iter().filter(|s| (s.1 - step).abs() <= 0.08 * step).count();
        let close = steps.iter().filter(|s| s.0 <= 3 && fits(s.1)).max_by(|a, b| support(a.1).cmp(&support(b.1)).then(a.1.total_cmp(&b.1)));
        close.or_else(|| steps.iter().filter(|s| fits(s.1)).max_by(|a, b| support(a.1).cmp(&support(b.1)).then(b.0.cmp(&a.0)))).map(|s| s.1)
    };
    let mut agreeing: Vec<f32> = steps.iter().map(|s| s.1).filter(|step| rough.is_none_or(|r| (step - r).abs() <= 0.08 * r)).collect();
    let pitch = median(&mut agreeing).filter(|p| *p > 4.0).unwrap_or(hint);
    let mut by_start: Vec<(f32, Anchor)> = found.into_iter().map(|a| (rows[a.r].mid() - pitch * a.k as f32, a)).collect();
    by_start.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut groups: Vec<Vec<(f32, Anchor)>> = Vec::new();
    for item in by_start {
        match groups.last_mut() {
            Some(group) if item.0 - group.last().map_or(item.0, |l| l.0) <= 0.4 * pitch => group.push(item),
            _ => groups.push(vec![item]),
        }
    }
    groups
        .into_iter()
        .map(|mut group| {
            // One row for a line, and one line for a row: the best fit of each.
            group.sort_by(|a, b| b.1.weight.cmp(&a.1.weight));
            let mut kept: Vec<(f32, Anchor)> = Vec::new();
            for item in group {
                if !kept.iter().any(|k| k.1.k == item.1.k || k.1.r == item.1.r) {
                    kept.push(item);
                }
            }
            let y0 = kept.iter().map(|k| k.0 * k.1.weight as f32).sum::<f32>() / kept.iter().map(|k| k.1.weight as f32).sum::<f32>();
            let mut anchors: Vec<Anchor> = kept.into_iter().map(|k| k.1).collect();
            anchors.sort_by_key(|a| a.k);
            Run { y0, pitch, anchors }
        })
        .collect()
}

/// The letters' places: column `c` begins at `x0 + c * cell`.
#[derive(Clone, Copy, Debug)]
struct Grid {
    x0: f32,
    cell: f32,
    /// How many columns the first line of the code is to the right (it began at the cursor).
    shift: isize,
    /// The left edge was measured on lines after the first, which begin at the page's edge.
    pinned: bool,
    /// How far off a column's place may be, in pixels: `near` where it was measured (around
    /// column `middle`), and `more` for each column away from there.
    middle: f32,
    near: f32,
    more: f32,
    /// Measured over many letters far apart: the width is worth keeping.
    wide: bool,
}

impl Grid {
    fn x(&self, col: usize, shift: isize) -> f32 {
        self.x0 + (col as isize + shift) as f32 * self.cell
    }

    fn col(&self, x: f32) -> f32 {
        (x - self.x0) / self.cell
    }

    /// The column of a place in the picture can be told (it is off by less than a fifth of a letter).
    fn sure(&self, col: f32) -> bool {
        self.near.hypot((col - self.middle) * self.more) <= 0.22 * self.cell
    }
}

/// A straight line through points (column, pixel): where column 0 is and how wide a column is,
/// and how sure that is (the middle column of the points, the error there, the error for each
/// column away from it, and whether they are many and far apart).
fn fit(points: &[(f32, f32)]) -> Option<(f32, f32, f32, f32, f32, bool)> {
    let line = |points: &[(f32, f32)]| -> Option<(f32, f32, f32, f32)> {
        let n = points.len() as f32;
        let (sc, sx) = points.iter().fold((0.0, 0.0), |(c, x), p| (c + p.0, x + p.1));
        let (mc, mx) = (sc / n, sx / n);
        let var: f32 = points.iter().map(|p| (p.0 - mc) * (p.0 - mc)).sum();
        if points.len() < 2 || var < 1.0 {
            return None;
        }
        let cell = points.iter().map(|p| (p.0 - mc) * (p.1 - mx)).sum::<f32>() / var;
        (cell > 3.0).then_some((mx - cell * mc, cell, mc, var))
    };
    // Twice more without the points that are off (a word read as two, or with a sign left out).
    let mut good = points.to_vec();
    for within in [0.5, 0.25] {
        let (x0, cell, ..) = line(&good)?;
        good.retain(|p| (p.1 - x0 - cell * p.0).abs() <= within * cell);
    }
    let (x0, cell, middle, var) = line(&good)?;
    let n = good.len() as f32;
    let off = (good.iter().map(|p| (p.1 - x0 - cell * p.0).powi(2)).sum::<f32>() / n).sqrt().max(1.0);
    Some((x0, cell, middle, off / n.sqrt(), off / var.sqrt(), good.len() >= 6 && var / n >= 100.0))
}

/// `more`: letters of the cursor's own line (column, pixel), for the first line or another.
fn grid(run: &Run, rows: &[Row], lines: &[Line], hint: Option<f32>, more: (&[(f32, f32)], &[(f32, f32)])) -> Option<Grid> {
    let points = |first: bool| -> Vec<(f32, f32)> {
        let all: Vec<(f32, f32, bool)> = run
            .anchors
            .iter()
            .filter(|a| (a.k == 0) == first)
            .flat_map(|a| a.pairs.iter().map(|(i, j)| (lines[a.k].col_of(lines[a.k].at[*i]) as f32, rows[a.r].glyphs[*j].left, rows[a.r].glyphs[*j].lead)))
            .collect();
        let leads: Vec<(f32, f32)> = all.iter().filter(|p| p.2).map(|p| (p.0, p.1)).collect();
        let mut points = if leads.len() >= 3 { leads } else { all.iter().map(|p| (p.0, p.1)).collect() };
        points.extend(if first { more.0 } else { more.1 });
        points
    };
    let (rest, first) = (points(false), points(true));
    let made = |m: (f32, f32, f32, f32, f32, bool), shift: isize, pinned: bool| Grid { x0: m.0, cell: m.1, shift, pinned, middle: m.2, near: m.3, more: m.4, wide: m.5 };
    let columns_right = |points: &[(f32, f32)], x0: f32, cell: f32| median(&mut points.iter().map(|p| (p.1 - x0) / cell - p.0).collect::<Vec<_>>()).map(|s| s.round());
    match (fit(&rest), fit(&first)) {
        // Measured on the lines that begin at the page's edge; the first line begins further right.
        (Some(m), on_first) if on_first.is_none_or(|f| m.3.hypot(20.0 * m.4) <= f.3.hypot(20.0 * f.4)) => {
            Some(made(m, columns_right(&first, m.0, m.1).map_or(0, |s| s as isize), true))
        }
        // Measured on the first line; the few letters of the others say how far left they begin.
        (_, Some(m)) => Some(match columns_right(&rest, m.0, m.1) {
            Some(s) => Grid { x0: m.0 + s * m.1, middle: m.2 - s, ..made(m, -s as isize, true) },
            None => made(m, 0, false),
        }),
        // Too few letters to measure: the width known from before, with the left edge of what is there.
        _ => {
            let cell = hint?;
            let (points, pinned) = if rest.is_empty() { (&first, false) } else { (&rest, true) };
            let (col, x) = points.first().copied()?;
            Some(Grid { x0: x - col * cell, cell, shift: 0, pinned, middle: col, near: 1.5, more: 0.004 * cell, wide: false })
        }
    }
}

/// The letters before the cursor in its own line, where they stand in the line: they say most
/// about where the cursor's column is (measured elsewhere, a small error grows along a long line).
fn own_points(row: Option<&Row>, line: &Line, grid: &Grid, shift: isize, caret: Caret) -> Vec<(f32, f32)> {
    let Some(row) = row else { return Vec::new() };
    let edge = grid.x(0, shift) - 0.6 * grid.cell;
    let glyphs: Vec<&Glyph> = row.glyphs.iter().filter(|g| g.left >= edge && g.mid() < caret.x).collect();
    let letters: Vec<char> = glyphs.iter().map(|g| g.c).collect();
    if letters.len() < 4 {
        return Vec::new();
    }
    let (wrong, pairs) = align(&letters, &line.sk);
    if wrong > (letters.len() / 5).max(1) {
        return Vec::new();
    }
    pairs.iter().filter(|(i, _)| glyphs[*i].lead).map(|(i, j)| (line.col_of(line.at[*j]) as f32, glyphs[*i].left)).collect()
}

/// How the letters read in a row fit a line of the code, between two columns.
#[derive(Clone, Copy, Debug, Default)]
struct Fit {
    hits: usize,
    misses: usize,
    expect: usize,
}

impl Fit {
    /// The line stands there.
    fn yes(&self) -> bool {
        self.hits >= 3 && self.hits * 4 >= (self.hits + self.misses) * 3 && self.hits * 5 >= self.expect * 2
    }

    /// Something else stands there.
    fn other(&self) -> bool {
        self.misses >= 3 && self.misses > self.hits
    }
}

fn fits(row: Option<&Row>, line: &Line, grid: &Grid, shift: isize, cols: (usize, usize), between: (f32, f32)) -> Fit {
    let mut fit = Fit { expect: line.letters(cols.0, cols.1), ..Fit::default() };
    let Some(row) = row else { return fit };
    for g in row.glyphs.iter().filter(|g| g.mid() >= between.0 && g.mid() <= between.1) {
        let col = grid.col(g.mid()).floor() as isize - shift;
        if col < cols.0 as isize || col >= cols.1 as isize {
            continue;
        }
        let same = (col - 1..=col + 1).any(|c| c >= 0 && line.cells.get(c as usize).copied().flatten().is_some_and(|(_, ch)| fold(ch) == Some(g.c)));
        if same {
            fit.hits += 1;
        } else {
            fit.misses += 1;
        }
    }
    fit
}

fn around(rows: &[Row], caret: Caret) -> Around {
    let letters = |glyphs: &mut dyn Iterator<Item = &Glyph>| -> Vec<char> { glyphs.map(|g| g.c).collect() };
    let here = rows.iter().find(|r| r.top <= caret.mid() && caret.mid() <= r.bottom);
    Around {
        above: rows.iter().rev().filter(|r| r.bottom < caret.mid()).take(4).map(|r| letters(&mut r.glyphs.iter())).collect(),
        below: rows.iter().filter(|r| r.top > caret.mid()).take(4).map(|r| letters(&mut r.glyphs.iter())).collect(),
        lead: here.map_or(Vec::new(), |r| letters(&mut r.glyphs.iter().filter(|g| g.mid() < caret.x))),
        trail: here.map_or(Vec::new(), |r| letters(&mut r.glyphs.iter().filter(|g| g.mid() >= caret.x))),
        x: caret.x,
    }
}

impl Around {
    /// The cursor is at the beginning of the same line of the page: the same before it on its
    /// line, which in an editor that numbers its lines is the line's number, and says it alone
    /// (an editor may put a notice of its own above the text meanwhile); else the same rows
    /// above as well.
    fn same_above(&self, other: &Around) -> bool {
        let rows = |a: &[Vec<char>], b: &[Vec<char>]| a.len().min(3) == b.len().min(3) && a.iter().zip(b).take(3).all(|(x, y)| alike(x, y));
        let numbered = !self.lead.is_empty() && self.lead.iter().all(|c| c.is_ascii_digit() || matches!(c, 'l' | 'o')) && self.lead == other.lead;
        numbered || (alike(&self.lead, &other.lead) && rows(&self.above, &other.above))
    }

    /// The same place on the same page.
    fn same(&self, other: &Around) -> bool {
        let rows = |a: &[Vec<char>], b: &[Vec<char>]| a.len().min(3) == b.len().min(3) && a.iter().zip(b).take(3).all(|(x, y)| alike(x, y));
        alike(&self.lead, &other.lead) && alike(&self.trail, &other.trail) && rows(&self.above, &other.above) && rows(&self.below, &other.below)
    }
}

/// What stood around the cursor, for the place where typing begins.
pub fn begin(view: &View) -> Option<Around> {
    view.caret.map(|caret| around(&rows(&without_caret(view.words, caret)), caret))
}

/// The words without the cursor: drawn between letters, it is often read as one more ("toLowe|"
/// comes out as "toLowel"), which also puts the letters beside it in the wrong places.
fn without_caret(words: &[Word], caret: Caret) -> Vec<Word> {
    let mut out = Vec::with_capacity(words.len() + 1);
    for word in words {
        let chars: Vec<char> = word.text.chars().collect();
        let on_row = word.y <= caret.mid() && caret.mid() <= word.y + word.h;
        let wide = word.w / chars.len().max(1) as f32;
        let read_as = |i: usize| chars.get(i).is_some_and(|c| "lI1|![]".contains(*c));
        let found = (on_row && word.x - 3.0 <= caret.x && caret.x <= word.x + word.w + 3.0)
            .then(|| ((caret.x - word.x) / wide).floor().max(0.0) as usize)
            .and_then(|i| [i, i.saturating_sub(1), i + 1].into_iter().find(|i| read_as(*i)));
        let Some(i) = found else {
            out.push(word.clone());
            continue;
        };
        let part = |from: usize, to: usize, left: f32, right: f32| Word { text: chars[from..to].iter().collect(), x: left, w: right - left, ..word.clone() };
        if i > 0 {
            out.push(part(0, i, word.x, caret.x - 1.0));
        }
        if i + 1 < chars.len() {
            out.push(part(i + 1, chars.len(), caret.x + 2.0, word.x + word.w));
        }
    }
    out
}

/// The place in the code the cursor is at.
pub fn look(view: &View, known: &Known) -> Look {
    let words = view.caret.map_or(view.words.to_vec(), |caret| without_caret(view.words, caret));
    let rows = rows(&words);
    let now = view.caret.map(|caret| around(&rows, caret));
    let done = |seen: Seen, cell: Option<f32>| Look { seen, around: now.clone(), cell };
    let Some(caret) = view.caret else { return done(Seen::Unsure("the cursor is not to be seen"), None) };
    let lines = lines(known.code, known.reached);
    // As ZHU's own count has it: when the picture cannot say more, and does not say otherwise.
    let counted = || expected(&rows, &lines, caret, known).map(|at| Seen::At(Place::On { at, blank: false }));
    let found = anchors(&rows, &lines);
    if found.is_empty() {
        let seen = bare(&rows, &lines, caret, known, now.as_ref()).map(Seen::At).or_else(counted);
        return done(seen.unwrap_or(Seen::Unsure("none of the code is to be seen")), None);
    }
    // The rows of the code the cursor is in: those most of the code stands in, if the lines just
    // above the cursor are in them too.
    let mut all = runs(found, &rows, caret.height.max(8.0));
    all.sort_by_key(|run| usize::MAX - run.anchors.iter().map(|a| a.weight).sum::<usize>());
    let mut unsure: Option<(Seen, Option<f32>)> = None;
    for run in &all {
        let k = (caret.mid() - run.y0) / run.pitch;


        if (k - k.round()).abs() > 0.35 || k.round() < 0.0 || k.round() as usize > lines.len() {
            continue;
        }
        let k = k.round() as usize;
        let Some(first) = grid(run, &rows, &lines, known.cell, (&[], &[])) else { continue };
        if k == lines.len() {
            // One row under the code.
            let sight = Sight { view, known, rows: &rows, lines: &lines, runs: &all, run, grid: first, caret, k };
            match sight.under() {
                Some(seen) => return done(seen, first.wide.then_some(first.cell)),
                None => continue,
            }
        }
        let row = row_at(&rows, run.y(k), run.pitch, first.x0 - first.cell);
        let own = own_points(row, &lines[k], &first, if k == 0 { first.shift } else { 0 }, caret);
        let grid = if k == 0 { grid(run, &rows, &lines, known.cell, (&own, &[])) } else { grid(run, &rows, &lines, known.cell, (&[], &own)) }.unwrap_or(first);
        let sight = Sight { view, known, rows: &rows, lines: &lines, runs: &all, run, grid, caret, k };
        let cell = grid.wide.then_some(grid.cell);
        // (Once the rows most of the code stands in leave it open, no other rows say where the
        // cursor is; they may still show a hole.)
        let placed = if unsure.is_none() { sight.place() } else { None };
        match placed {
            Some(seen @ Seen::At(_)) => return done(seen, cell),
            // Not to be told with the code standing as it was typed: whole lines of it may be
            // gone above the cursor's line.
            other => match sight.hole(now.as_ref()) {
                Some(seen) => return done(seen, cell),
                None => {
                    // A later line of the code may have come up into the cursor's row without
                    // being found by its letters (a line read badly, or only begun): each is
                    // tried there, and it counts when it is one only.
                    // (An empty line of the code too: `hole` knows it by the lines under it.)
                    let later: Vec<Seen> = (k + 1..lines.len())
                        .filter_map(|k2| {
                            let up = Run { y0: run.y0 + (k as f32 - k2 as f32) * run.pitch, pitch: run.pitch, anchors: Vec::new() };
                            Sight { view, known, rows: &rows, lines: &lines, runs: &all, run: &up, grid, caret, k: k2 }.hole(now.as_ref())
                        })
                        .collect();
                    if let [one] = &later[..] {
                        return done(one.clone(), cell);
                    }
                    unsure = unsure.or(other.map(|seen| (seen, cell)));
                }
            },
        }
    }
    if let Some((seen, cell)) = unsure {
        return done(seen, cell);
    }
    let seen = counted().or_else(|| few(&rows, &lines, caret, known).map(Seen::At));
    done(seen.unwrap_or(Seen::Unsure("the cursor is not in the code")), None)
}

/// The row of words at this height. Words of another part of the window (a list of files beside
/// the editor, say) may stand at nearly the same height and be read as a row of their own: of
/// such rows, the one with the most letters from `left` on, where the editor's text is.
fn row_at(rows: &[Row], y: f32, pitch: f32, left: f32) -> Option<&Row> {
    rows.iter().filter(|r| (r.mid() - y).abs() <= 0.35 * pitch).max_by_key(|r| r.glyphs.iter().filter(|g| g.left >= left).count())
}

/// Whether a piece of the code stands in its place in the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    There,
    Gone,
    /// Out of the picture, or something is there that cannot be told.
    Unknown,
}

/// The picture, with the rows the code stands in and the cursor's line `k`.
struct Sight<'a> {
    view: &'a View<'a>,
    known: &'a Known<'a>,
    rows: &'a [Row],
    lines: &'a [Line],
    runs: &'a [Run],
    run: &'a Run,
    grid: Grid,
    caret: Caret,
    k: usize,
}

impl Sight<'_> {
    fn shift(&self, k: usize) -> isize {
        if k == 0 { self.grid.shift } else { 0 }
    }

    fn row(&self, k: usize) -> Option<&Row> {
        row_at(self.rows, self.run.y(k), self.run.pitch, self.grid.x0 - self.grid.cell)
    }

    /// The middle of a row, where letters are and the lines drawn around a row are not.
    fn band(&self, k: usize) -> (f32, f32) {
        (self.run.y(k) - 0.25 * self.run.pitch, self.run.y(k) + 0.25 * self.run.pitch)
    }

    /// A line found where rows are spaced differently (editors put notes of their own between
    /// lines), on its side of the cursor.
    fn elsewhere(&self, k: usize) -> bool {
        self.runs.iter().filter(|run| !std::ptr::eq(*run, self.run)).flat_map(|run| &run.anchors).any(|a| {
            let row = &self.rows[a.r];
            a.k == k && if k < self.k { row.bottom < self.caret.mid() } else { row.top > self.caret.mid() }
        })
    }

    /// Whether line `k` stands in its row from column `from` on (`after`: right of the cursor).
    fn is(&self, k: usize, from: usize, after: Option<f32>) -> Is {
        let (line, grid, shift) = (&self.lines[k], &self.grid, self.shift(k));
        let Some((first, last)) = line.extent(from, usize::MAX) else { return Is::Unknown };
        if after.is_none() && from == 0 && (self.run.has(k) || self.elsewhere(k)) {
            return Is::There;
        }
        let (x_first, x_last) = (grid.x(first, shift), grid.x(last, shift));
        let fit = fits(self.row(k), line, grid, shift, (from, line.cols()), (after.unwrap_or(x_first - 0.6 * grid.cell), f32::MAX));
        if fit.yes() {
            return Is::There;
        }
        let y = self.run.y(k);
        if y - 0.5 * self.run.pitch < 0.0 || y + 0.5 * self.run.pitch > self.view.height {
            return Is::Unknown;
        }
        // Read badly or not at all: the picture says whether anything is drawn there, and from
        // where to where.
        // (Not further left than half a letter: an editor's margin begins right beside its text.)
        let left = after.map_or(x_first - 0.45 * grid.cell, |x| x + 2.5);
        match (self.view.ink)(left, x_last + 1.5 * grid.cell, self.band(k).0, self.band(k).1) {
            None => Is::Gone,
            Some(_) if fit.other() => Is::Unknown,
            Some((a, b)) if (a - x_first).abs() <= 0.9 * grid.cell && (b - x_last).abs() <= 0.9 * grid.cell => Is::There,
            Some(_) => Is::Unknown,
        }
    }

    /// The cursor is at the beginning of an empty row right under the end of the code: on the
    /// empty line ZHU keeps under the code in a code editor (plan.rs), where a click below the
    /// text puts it. None: it is not.
    fn under(&self) -> Option<Seen> {
        let (grid, caret) = (&self.grid, self.caret);
        let mut last = (0..self.lines.len()).rev().filter(|j| !self.lines[*j].blank()).take(3).peekable();
        if self.known.reached == 0 || last.peek().is_none() || last.any(|j| self.is(j, 0, None) != Is::There && !self.elsewhere(j)) {
            return None;
        }
        // (At the row's beginning, or behind spaces the editor itself put on that line: a
        // JetBrains IDE indents it, and a click below the text goes to the line's end.)
        let at_col = grid.col(caret.x) + 0.1;
        if at_col.round() < 0.0 || at_col.round() > 60.0 || (at_col - at_col.round()).abs() > 0.35 {
            return None;
        }
        let widest = self.lines.iter().map(|l| l.cols()).max().unwrap_or(0).max(40);
        let (top, bottom) = self.band(self.k);
        let before = (self.view.ink)(grid.x(0, 0) - 0.45 * grid.cell, caret.x - 2.5, top, bottom);
        let after = (self.view.ink)(caret.x + 2.5, grid.x(widest, 0), top, bottom);
        (before.is_none() && after.is_none()).then_some(Seen::At(Place::Past { at: self.known.reached, back: at_col.round() as usize + 1, under: true }))
    }

    /// The measured column can be one off far along a line (letters that are not all of one
    /// width, a letter's width measured a little wrong). The letters read before the cursor say
    /// it too: when they are not those of the line up to place `n`, but are those up to the place
    /// just before or just after it, that is the place.
    fn by_letters(&self, line: &Line, n: usize) -> Option<usize> {
        let before = before_caret(self.rows, self.caret);
        let want = |n: usize| -> Vec<char> { line.sk.iter().zip(&line.at).filter(|(_, at)| **at < n).map(|(c, _)| *c).collect() };
        let ends = |n: usize| {
            let want = want(n);
            want.len() >= 3 && before.ends_with(&want)
        };
        if ends(n) {
            return None;
        }
        // A letter right at the cursor may have been taken for the cursor itself and left out
        // (`without_caret`): if the words as they were read do show the line up to `n`, the
        // letters say nothing against it.
        let caret = self.caret;
        let raw: Vec<char> = rows(self.view.words).iter().find(|r| r.top <= caret.mid() && caret.mid() <= r.bottom).map_or(Vec::new(), |r| r.glyphs.iter().filter(|g| g.left < caret.x).map(|g| g.c).collect());
        let all = want(n);
        if all.len() < 3 || raw.ends_with(&all) {
            return None;
        }
        let near: Vec<usize> = [n.checked_sub(1), (n < line.text.len()).then_some(n + 1)].into_iter().flatten().filter(|m| want(*m) != want(n) && ends(*m)).collect();
        match near[..] {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Line `j` of the code stands in the row at height `y`, from its first column on.
    fn stands_at(&self, j: usize, y: f32) -> bool {
        let (line, grid, shift) = (&self.lines[j], &self.grid, self.shift(j));
        let Some((first, last)) = line.extent(0, usize::MAX) else { return false };
        if y - 0.5 * self.run.pitch < 0.0 || y + 0.5 * self.run.pitch > self.view.height {
            return false;
        }
        let row = row_at(self.rows, y, self.run.pitch, grid.x0 - grid.cell);
        let fit = fits(row, line, grid, shift, (0, line.cols()), (grid.x(first, shift) - 0.6 * grid.cell, f32::MAX));
        if fit.yes() {
            return true;
        }
        // Too short to be read (a closing bracket alone): drawn from where to where it must be.
        let (x_first, x_last) = (grid.x(first, shift), grid.x(last, shift));
        line.letters(0, line.cols()) < 3
            && !fit.other()
            && (self.view.ink)(x_first - 0.45 * grid.cell, x_last + 1.5 * grid.cell, y - 0.25 * self.run.pitch, y + 0.25 * self.run.pitch)
                .is_some_and(|(a, b)| (a - x_first).abs() <= 0.9 * grid.cell && (b - x_last).abs() <= 0.9 * grid.cell)
    }

    /// Whole lines of the code are gone above the cursor's line: that line stands there from its
    /// first column, with the cursor at its beginning, and above it stand the lines of the code
    /// up to an earlier one (or, with all of the beginning gone, what stood above the code when
    /// typing began). None: that is not what the picture shows, or not for one place only.
    ///
    /// The cursor's line may be an empty line of the code (a line taken away whole, with a triple
    /// click say, leaves the cursor on the empty line that came after it). It has no letters to
    /// know it by: its row is empty, and the lines of the code that come after it stand right
    /// under it.
    fn hole(&self, now: Option<&Around>) -> Option<Seen> {
        let (k, grid, caret, known) = (self.k, &self.grid, self.caret, self.known);
        if !known.edited || k == 0 || k >= self.lines.len() || self.lines[k].start >= known.reached {
            return None;
        }
        let at_col = grid.col(caret.x) + 0.1;
        if at_col.round() != 0.0 || (at_col - at_col.round()).abs() > 0.35 {
            return None;
        }
        let y = |rows_up: usize| self.run.y(k) - rows_up as f32 * self.run.pitch;
        let widest = self.lines.iter().map(|l| l.cols()).max().unwrap_or(0).max(40);
        let empty = |y: f32| (self.view.ink)(grid.x(0, 0) - 0.45 * grid.cell, grid.x(widest, 0), y - 0.25 * self.run.pitch, y + 0.25 * self.run.pitch).is_none();
        if self.lines[k].blank() {
            // (The cursor itself is drawn in that row: what is before and after it is looked at.)
            let (top, bottom) = (y(0) - 0.25 * self.run.pitch, y(0) + 0.25 * self.run.pitch);
            let bare = (self.view.ink)(grid.x(0, 0) - 0.45 * grid.cell, caret.x - 2.5, top, bottom).is_none() && (self.view.ink)(caret.x + 2.5, grid.x(widest, 0), top, bottom).is_none();
            // Under it: the next lines of the code that were typed to their end, two at most.
            let below: Vec<usize> = (k + 1..self.lines.len()).filter(|j| !self.lines[*j].blank() && self.lines[*j].end() <= known.reached).take(2).collect();
            if !bare || below.is_empty() || !below.iter().all(|j| self.stands_at(*j, self.run.y(*j))) {
                return None;
            }
        } else if self.is(k, 0, Some(caret.x)) != Is::There {
            return None;
        }
        // The lines up to `a` stand right above the cursor's line: the last three that show
        // something in their rows, and an empty row where the line just above is an empty one.
        let above = |a: usize| {
            let shown: Vec<usize> = (0..a).rev().filter(|j| !self.lines[*j].blank()).take(3).collect();
            !shown.is_empty() && shown.iter().all(|j| self.stands_at(*j, y(a - j))) && (!self.lines[a - 1].blank() || empty(y(1)))
        };
        // None of the code above: what stood above the cursor when typing began stands there, or
        // the editor numbers its lines and this is the first line of the page (before the
        // cursor, at the beginning of its line, stands only the number 1).
        let beginning = || known.base.zip(now).is_some_and(|(base, now)| base.same_above(now)) || now.is_some_and(|now| now.lead == ['l']);
        let mut found = None;
        if let Some(at) = known.spot {
            // The editor says where the cursor is: the line of the code that begins there.
            found = self.lines[..k].iter().position(|line| line.start == at);
        } else {
            for a in 0..k {
                if if a == 0 { beginning() } else { above(a) } {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(a);
                }
            }
        }
        let a = found?;
        let (at, until) = (self.lines[a].start, self.lines[k].start);
        Some(Seen::At(Place::Missing { at, until, over: known.reached - until, blank: false }))
    }

    /// None: these are not the rows the cursor's line is in.
    fn place(&self) -> Option<Seen> {
        let (k, grid, caret, known) = (self.k, &self.grid, self.caret, self.known);
        let (line, shift) = (&self.lines[k], self.shift(k));
        // The lines just above the cursor's are in their places.
        let above = (0..k).rev().filter(|j| !self.lines[*j].blank()).take(3);
        if above.clone().any(|j| self.is(j, 0, None) != Is::There && !self.elsewhere(j)) {
            return None;
        }

        // The cursor's column, measured.
        let at_col = grid.col(caret.x) + 0.1 - shift as f32;
        let col = at_col.round();
        if (at_col - col).abs() > 0.35 || col < 0.0 || !grid.sure(at_col + shift as f32) {
            return Some(Seen::Unsure("the cursor's column cannot be measured"));
        }
        let col = col as usize;
        let edge = grid.x(0, shift) - 0.6 * grid.cell;
        // What is drawn before the cursor, from where the line's first letter must be (not further
        // left than half a letter: an editor's margin begins right beside its text).
        let from = line.extent(0, col).map_or(grid.x(0, shift) - 0.15 * grid.cell, |(first, _)| grid.x(first, shift) - 0.45 * grid.cell);
        let (n, blank) = match (self.view.ink)(from, caret.x - 2.5, self.band(k).0, self.band(k).1) {
            // Nothing but spaces before the cursor: the code's own, or left over.
            None => match line.index_at(col).filter(|n| (grid.pinned || k == 0) && line.text[..*n].iter().all(|c| c.is_whitespace())) {
                Some(n) => (n, false),
                None => (0, true),
            },
            Some((a, b)) => {
                let Some(n) = line.index_at(col) else {
                    // Behind the end of the code on its last line, with all of that line before
                    // it: behind closers the editor put there.
                    let cols = line.cols();
                    let whole = k + 1 == self.lines.len() && line.end() == known.reached && col <= cols + 8 && !fits(self.row(k), line, grid, shift, (0, cols), (edge, grid.x(cols, shift))).other();
                    return Some(if whole { Seen::At(Place::Past { at: known.reached, back: col - cols, under: false }) } else { Seen::Unsure("more stands before the cursor than the code has") });
                };
                let fit = fits(self.row(k), line, grid, shift, (0, col), (edge, caret.x));
                let drawn = line.extent(0, col).is_some_and(|(first, last)| (a - grid.x(first, shift)).abs() <= 0.9 * grid.cell && (b - grid.x(last, shift)).abs() <= 0.9 * grid.cell);
                if fit.other() || !drawn {
                    return Some(Seen::Unsure("something else stands before the cursor"));
                }
                (self.by_letters(line, n).unwrap_or(n), false)
            }
        };
        let at = line.start + n;
        let on = Seen::At(Place::On { at, blank });
        if at >= known.reached {
            return Some(on);
        }

        // More of the code was typed than stands before the cursor: is the rest still there, after
        // it? The rest of the cursor's line, then the lines below that show something.
        let mut rest: Vec<(usize, Is)> = Vec::new();
        let own = !blank && line.extent(col, usize::MAX).is_some();
        let widest = self.lines.iter().map(|l| l.cols()).max().unwrap_or(0).max(40);
        let (top, bottom) = self.band(k);
        let drawn_after = (self.view.ink)(caret.x + 2.5, grid.x(widest + 4, 0), top, bottom).is_some();
        if !own && drawn_after && known.edited {
            // The code's line ends at the cursor, yet something stands after it: another line
            // of the code may have come up here (lines gone in between, `hole`).
            return Some(Seen::Unsure("something else stands after the cursor"));
        }
        if own {
            rest.push((line.end(), self.is(k, col, Some(caret.x))));
        }
        for next in (k + 1..self.lines.len()).filter(|j| !self.lines[*j].blank()) {
            rest.push((self.lines[next].end(), self.is(next, 0, None)));
            if self.run.y(next) > self.view.height {
                break;
            }
        }
        let there = rest.iter().take_while(|p| p.1 == Is::There).count();
        // A piece is missing inside the cursor's line: the rest of that line is not in its place,
        // but something is drawn right of the cursor. In a line the code goes on after, that
        // can only be the line's own rest. In the last line typed, the user's own text may
        // follow: there the letters read after the cursor must be the line's last ones.
        let shifted = known.edited && own && rest[0].1 != Is::There && drawn_after;
        let inline = shifted && {
            let after: Vec<char> = self.rows.iter().find(|r| r.top <= caret.mid() && caret.mid() <= r.bottom).map_or(Vec::new(), |r| r.glyphs.iter().filter(|g| g.mid() >= caret.x).map(|g| g.c).collect());
            // (Read letter by letter, one in five may be wrong.)
            let ends = (1..=line.sk.len()).contains(&after.len()) && alike(&line.sk[line.sk.len() - after.len()..], &after);
            k + 1 < self.lines.len() || ends
        };
        if rest[there..].iter().any(|p| p.1 == Is::There) {
            return Some(if inline { Seen::At(Place::Inline { at }) } else { Seen::Unsure("a piece of the code is missing in the middle") });
        }
        if inline {
            return Some(Seen::At(Place::Inline { at }));
        }
        let behind = |end: usize| Seen::At(Place::Behind { at: end, over: end - at });
        Some(match (there, rest.get(there).map(|p| p.1)) {
            // Deleted from the end, by keys alone: the cursor is at the end of what is left.
            (0, _) if !known.moved => on,
            // What came next is gone: the end was deleted.
            (0, Some(Is::Gone)) => on,
            // It stands there up to a place and no further (when nothing was taken away, that is
            // only where the window ends).
            (_, Some(Is::Gone)) if known.edited => behind(rest[there - 1].0),
            // Nothing to be seen of what follows. Was nothing taken away, it is all there, further
            // down; else only if the user's own text is seen to follow.
            (0, next) if known.edited => {
                let now = around(self.rows, caret);
                let theirs = known.base.is_some_and(|base| base.below.first().zip(now.below.first()).is_some_and(|(a, b)| alike(a, b)));
                if next.is_none() || theirs { on } else { Seen::Unsure("what follows the cursor cannot be seen") }
            }
            _ => behind(known.reached),
        })
    }
}

fn line_of(lines: &[Line], at: usize) -> usize {
    lines.iter().rposition(|l| l.start <= at).unwrap_or(0)
}

fn before_caret(rows: &[Row], caret: Caret) -> Vec<char> {
    let row = rows.iter().find(|r| r.top <= caret.mid() && caret.mid() <= r.bottom);
    row.map_or(Vec::new(), |r| r.glyphs.iter().filter(|g| g.mid() < caret.x).map(|g| g.c).collect())
}

/// ZHU's own count, if the letters before the cursor are those of the code up to there (and
/// nothing but a line number or the user's own text before them).
fn expected(rows: &[Row], lines: &[Line], caret: Caret, known: &Known) -> Option<usize> {
    let typed = known.expect?;
    let k = line_of(lines, typed);
    let line = &lines[k];
    let want: Vec<char> = line.sk.iter().zip(&line.at).filter(|(_, at)| line.start + **at < typed).map(|(c, _)| *c).collect();
    let before = before_caret(rows, caret);
    let lead = before.len().checked_sub(want.len())?;
    let most = if k == 0 { known.base.map_or(4, |b| b.lead.len()) } else { 4 };
    (before[lead..] == want[..] && lead <= most).then_some(typed)
}

/// A first line too short to be found by its letters, or to be measured: as much of it as stands
/// before the cursor.
fn few(rows: &[Row], lines: &[Line], caret: Caret, known: &Known) -> Option<Place> {
    let [line] = lines else { return None };
    let before = before_caret(rows, caret);
    let had = known.base.map_or(0, |b| b.lead.len());
    let typed = &before[had.min(before.len())..];
    if typed.is_empty() || !line.sk.starts_with(typed) {
        return None;
    }
    // Signs and spaces after the last letter cannot be read: ZHU's count says, if it fits.
    let last = line.at[typed.len() - 1] + 1;
    let next = line.at.get(typed.len()).copied().unwrap_or(line.text.len());
    let at = known.expect.filter(|e| (last..=next).contains(e)).or((next == last).then_some(last))?;
    Some(Place::On { at, blank: false })
}

/// With no line of the code to be read in the picture: everything was deleted (the page is as it
/// was when typing began), or only a few letters were typed yet.
fn bare(rows: &[Row], lines: &[Line], caret: Caret, known: &Known, now: Option<&Around>) -> Option<Place> {
    if known.reached == 0 {
        return Some(Place::On { at: 0, blank: false });
    }
    if let Some(place) = few(rows, lines, caret, known) {
        return Some(place);
    }
    let (base, now) = (known.base?, now?);
    base.same(now).then_some(Place::On { at: 0, blank: now.lead.is_empty() && (now.x - base.x).abs() > 2.0 })
}

// ------------------------------------------------------------------ the picture itself

/// A picture of a window: blue, green, red and one unused byte for each pixel, row after row.
pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// A thin upright line of one colour: what a text cursor looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub x: usize,
    pub top: usize,
    pub height: usize,
}

fn far(a: [u8; 3], b: [u8; 3], by: u8) -> bool {
    a.iter().zip(b).any(|(x, y)| x.abs_diff(y) > by)
}

impl Shot {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 4;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }

    /// The first and last column that has something drawn on it in a rectangle (anything that is
    /// not the colour most of it has).
    pub fn ink(&self, left: f32, right: f32, top: f32, bottom: f32) -> Option<(f32, f32)> {
        let clamp = |v: f32, max: usize| (v.round().max(0.0) as usize).min(max);
        let (x0, x1, y0, y1) = (clamp(left, self.w), clamp(right, self.w), clamp(top, self.h), clamp(bottom, self.h));
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let mut seen: HashMap<[u8; 3], usize> = HashMap::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let c = self.at(x, y);
                *seen.entry([c[0] >> 3, c[1] >> 3, c[2] >> 3]).or_default() += 1;
            }
        }
        let ground = seen.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| [c[0] << 3 | 4, c[1] << 3 | 4, c[2] << 3 | 4])?;
        // A line one pixel wide (editors draw such to show indentation) is not text.
        let mark = |x: usize| (y0..y1).any(|y| far(self.at(x, y), ground, 56));
        let drawn = |x: usize| mark(x) && ((x > x0 && mark(x - 1)) || (x + 1 < x1 && mark(x + 1)));
        let first = (x0..x1).find(|x| drawn(*x))?;
        let last = (x0..x1).rev().find(|x| drawn(*x))?;
        Some((first as f32, last as f32))
    }

    /// Thin upright lines between `min` and `max` pixels high that stand out from what is beside
    /// them: the text cursor is one of them, when it is shown.
    pub fn bars(&self, min: usize, max: usize) -> Vec<Bar> {
        let mut out = Vec::new();
        for x in 1..self.w.saturating_sub(1) {
            let mut y = 0;
            while y < self.h {
                let c = self.at(x, y);
                let mut end = y + 1;
                while end < self.h && !far(self.at(x, end), c, 24) {
                    end += 1;
                }
                let len = end - y;
                if len >= min && len <= max && self.thin(x, y, end, c) {
                    out.push(Bar { x, top: y, height: len });
                }
                y = end;
            }
        }
        out
    }

    fn thin(&self, x: usize, top: usize, end: usize, c: [u8; 3]) -> bool {
        let like = |col: usize| (top..end).filter(|y| !far(self.at(col, *y), c, 40)).count();
        let len = end - top;
        // Its left edge: what is beside it is something else, but for a letter of the same colour
        // that may touch it for part of its height.
        if like(x - 1) * 10 > len * 4 {
            return false;
        }
        let mut width = 1;
        while x + width < self.w && like(x + width) * 10 >= len * 9 {
            width += 1;
            if width > 3 {
                return false;
            }
        }
        // It stands out from what is beside it, over most of its height.
        (top..end).filter(|y| far(self.at(x - 1, *y), c, 70)).count() * 2 >= len
    }
}

/// How high a text cursor can be in a picture with these words: about as high as the tallest
/// signs (brackets reach from the top of a line to its bottom, as the cursor does) up to a full
/// line with space around it. Upright strokes of letters that are as high are told from the
/// cursor by their not blinking.
pub fn bar_heights(words: &[Word]) -> Option<(usize, usize)> {
    let mut heights: Vec<f32> = words.iter().map(|w| w.h).collect();
    let middle = median(&mut heights)?;
    let tall = heights[(heights.len() * 95 / 100).min(heights.len() - 1)];
    Some(((tall - 2.0).max(middle * 1.1).round() as usize, (middle * 2.8).round() as usize))
}

/// An editor's window as a picture would show it, for the tests here and in session.rs.
#[cfg(test)]
pub mod fake {
    use super::*;

    pub const CELL: f32 = 9.5;
    pub const PITCH: f32 = 24.0;
    pub const LEFT: f32 = 160.0;
    pub const TOP: f32 = 110.0;

    /// The page's lines in letters of one width, line numbers before them, a menu above and a
    /// status bar below.
    pub struct Screen {
        pub page: Vec<String>,
        /// The cursor: line and column, from 0.
        pub caret: (usize, usize),
        /// Words that are not read at all (1 is always read as l, and signs alone never).
        pub unread: Vec<&'static str>,
        pub height: f32,
    }

    impl Screen {
        /// A page holding the text before and after the cursor.
        pub fn new(before: &str, after: &str) -> Screen {
            let text = format!("{before}{after}");
            let line = before.matches('\n').count();
            let col = before.rsplit('\n').next().unwrap_or("").chars().count();
            Screen { page: text.split('\n').map(String::from).collect(), caret: (line, col), unread: Vec::new(), height: 1000.0 }
        }

        fn words(&self) -> Vec<Word> {
            let mut out = vec![
                Word { text: "File".into(), x: 20.0, y: 12.0, w: 30.0, h: 12.0 },
                Word { text: "Edit".into(), x: 60.0, y: 12.0, w: 30.0, h: 12.0 },
                Word { text: "UTF-8".into(), x: 900.0, y: self.height - 20.0, w: 40.0, h: 11.0 },
            ];
            for (i, line) in self.page.iter().enumerate() {
                let y = TOP + i as f32 * PITCH + 5.0;
                if y + 14.0 > self.height - 30.0 {
                    break;
                }
                let number = (i + 1).to_string();
                out.push(Word { text: number.clone(), x: 110.0, y, w: 8.0 * number.len() as f32, h: 11.0 });
                let chars: Vec<char> = line.chars().collect();
                let mut col = 0;
                while col < chars.len() {
                    if chars[col] == ' ' {
                        col += 1;
                        continue;
                    }
                    let end = (col..chars.len()).find(|c| chars[*c] == ' ').unwrap_or(chars.len());
                    let word: String = chars[col..end].iter().collect();
                    if !self.unread.iter().any(|u| word.contains(u)) && word.chars().any(|c| c.is_alphanumeric()) {
                        out.push(Word { text: word.replace('1', "l").replace('O', "0"), x: LEFT + col as f32 * CELL + 1.0, y, w: (end - col) as f32 * CELL - 2.0, h: 14.0 });
                    }
                    col = end;
                }
            }
            out
        }

        fn ink(&self, left: f32, right: f32, top: f32, bottom: f32) -> Option<(f32, f32)> {
            let mut found: Option<(f32, f32)> = None;
            for (i, line) in self.page.iter().enumerate() {
                let mid = TOP + i as f32 * PITCH + PITCH / 2.0;
                if mid < top || mid > bottom || mid > self.height - 30.0 {
                    continue;
                }
                for (col, c) in line.chars().enumerate() {
                    let (a, b) = (LEFT + col as f32 * CELL + 1.0, LEFT + (col + 1) as f32 * CELL - 1.0);
                    if c != ' ' && b > left && a < right {
                        found = Some((found.map_or(a, |f| f.0.min(a)), found.map_or(b, |f| f.1.max(b))));
                    }
                }
            }
            found
        }

        fn caret(&self) -> Option<Caret> {
            Some(Caret { x: LEFT + self.caret.1 as f32 * CELL, top: TOP + self.caret.0 as f32 * PITCH, height: PITCH })
        }

        pub fn look(&self, known: &Known, caret: bool) -> Look {
            let words = self.words();
            let ink = |l: f32, r: f32, t: f32, b: f32| self.ink(l, r, t, b);
            super::look(&View { words: &words, caret: self.caret().filter(|_| caret), height: self.height, ink: &ink }, known)
        }

        pub fn around(&self) -> Around {
            let words = self.words();
            let ink = |l: f32, r: f32, t: f32, b: f32| self.ink(l, r, t, b);
            begin(&View { words: &words, caret: self.caret(), height: self.height, ink: &ink }).unwrap()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{Screen, PITCH, TOP};
    use super::*;

    const CODE: &str = "import java.util.Arrays;\n\npublic class AnagramCheck {\n\n    public static boolean areAnagrams(String str1, String str2) {\n\n        // Remove spaces and convert to lowercase\n        str1 = str1.replaceAll(\"\\\\s\", \"\").toLowerCase();\n        str2 = str2.replaceAll(\"\\\\s\", \"\").toLowerCase();\n\n        if (str1.length() != str2.length()) {\n            return false;\n        }\n\n        char[] arr1 = str1.toCharArray();\n        char[] arr2 = str2.toCharArray();\n        Arrays.sort(arr1);\n        Arrays.sort(arr2);\n\n        return Arrays.equals(arr1, arr2);\n    }\n}";

    /// What is seen of the code typed up to `reached`. `edited`: the user took text away. The
    /// cursor counts as put somewhere by the user.
    fn see(page: &Screen, reached: usize, edited: bool, base: Option<&Around>) -> Seen {
        let code: Vec<char> = CODE.chars().collect();
        page.look(&Known { code: &code, reached, edited, moved: true, expect: None, base, cell: None, spot: None }, true).seen
    }

    fn at(part: &str) -> usize {
        CODE.find(part).unwrap()
    }

    fn on(at: usize) -> Seen {
        Seen::At(Place::On { at, blank: false })
    }

    #[test]
    fn at_the_end_of_what_was_typed() {
        for n in [at("public class") + 9, at("return false"), at("Arrays.sort(arr2)") + 8, CODE.len() - 3, CODE.len()] {
            assert_eq!(see(&Screen::new(&CODE[..n], ""), n, false, None), on(n), "{n}");
        }
        // With the user's own text above and below.
        let n = at("char[] arr2");
        let page = Screen::new(&format!("// mine\nclass Mine {{}}\n\n{}", &CODE[..n]), "\n\n// more of mine\nint x = 12345;");
        assert_eq!(see(&page, n, false, None), on(n));
    }

    #[test]
    fn the_end_deleted_goes_on_from_what_is_left() {
        let reached = at("Arrays.sort(arr2)");
        for n in [at("return false") + 4, at("if (str1") + 12, at("str2 = str2") + 30, at("        }\n\n        char") + 9, at("// Remove")] {
            assert_eq!(see(&Screen::new(&CODE[..n], ""), reached, true, None), on(n), "{n}");
        }
        // The same when words are not read at all (signs in other colours often are not).
        let n = at("str2 = str2") + 40;
        let mut page = Screen::new(&CODE[..n], "");
        page.unread = vec!["replaceAll"];
        assert_eq!(see(&page, reached, true, None), on(n));
    }

    #[test]
    fn everything_deleted_begins_again() {
        let reached = at("Arrays.sort");
        let empty = Screen::new("", "");
        assert_eq!(see(&empty, reached, true, Some(&empty.around())), on(0));
        let mine = Screen::new("// my notes\nint before = 1;\n", "\nint after = 22222;");
        assert_eq!(see(&mine, reached, true, Some(&mine.around())), on(0));
        // Somewhere else on the page, with none of the code in sight: not for guessing.
        let other = Screen::new("// my notes\nint before = 1;\n\nint after = 22222;\n", "");
        assert_eq!(see(&other, reached, true, Some(&mine.around())), Seen::Unsure("none of the code is to be seen"));
        assert_eq!(see(&empty, reached, true, None), Seen::Unsure("none of the code is to be seen"));
    }

    #[test]
    fn the_cursor_back_in_the_code_goes_behind_what_is_there() {
        let reached = at("Arrays.sort(arr2)");
        for n in [0, at("public class") + 7, at("return false"), at("        }\n\n        char") + 9] {
            let page = Screen::new(&CODE[..n], &CODE[n..reached]);
            assert_eq!(see(&page, reached, false, None), Seen::At(Place::Behind { at: reached, over: reached - n }), "{n}");
        }
        // The end of it is below what the window shows.
        let n = at("public class") + 7;
        let mut page = Screen::new(&CODE[..n], &CODE[n..reached]);
        page.height = TOP + 8.0 * PITCH;
        assert_eq!(see(&page, reached, false, None), Seen::At(Place::Behind { at: reached, over: reached - n }));
    }

    #[test]
    fn a_hole_in_the_middle_is_not_guessed_at() {
        let reached = at("Arrays.sort(arr2)");
        let (n, later) = (at("        // Remove"), at("        if (str1"));
        let page = Screen::new(&CODE[..n], &CODE[later..reached]);
        // Whole lines gone, the cursor at the beginning of the line that follows them: seen.
        assert_eq!(see(&page, reached, true, None), Seen::At(Place::Missing { at: n, until: later, over: reached - later, blank: false }));
        // The first lines gone, on a page that began with the user's own text above.
        let (mine, later) = ("// mine\nclass Mine {}\n", at("    public static"));
        let base = Screen::new(mine, "").around();
        let page = Screen::new(mine, &CODE[later..reached]);
        assert_eq!(see(&page, reached, true, Some(&base)), Seen::At(Place::Missing { at: 0, until: later, over: reached - later, blank: false }));
        // A piece gone inside a line, the rest of the line and the lines below still there.
        let (n, later) = (at("boolean areAnagrams"), at("areAnagrams"));
        let page = Screen::new(&CODE[..n], &CODE[later..reached]);
        assert_eq!(see(&page, reached, true, None), Seen::At(Place::Inline { at: n }));
        // In the last line typed: the letters after the cursor are the line's last ones.
        let (n, later, end) = (at("arr1 = str1") + 7, at("str1.toCharArray") + 5, at("        char[] arr2") - 1);
        let page = Screen::new(&CODE[..n], &CODE[later..end]);
        assert_eq!(see(&page, end, true, None), Seen::At(Place::Inline { at: n }));
        // There with the user's own text after it instead: not for guessing.
        let page = Screen::new(&CODE[..n], "something of my own");
        assert!(matches!(see(&page, end, true, None), Seen::Unsure(_)));
        // A whole line gone (chosen with a triple click and deleted) just above an empty line of
        // the code: the cursor is left on that empty line, which has no letters to know it by.
        let (from, until, end) = (at("    public static"), at("\n        // Remove"), at(").toLowerCase") + 8);
        let page = Screen::new(&CODE[..from], &CODE[until..end]);
        assert_eq!(see(&page, end, true, None), Seen::At(Place::Missing { at: from, until, over: end - until, blank: false }));
        // An empty line of the code with nothing gone above it is not taken for that.
        let n = at("\n        // Remove");
        let page = Screen::new(&CODE[..n], &CODE[n..end]);
        assert!(!matches!(see(&page, end, true, None), Seen::At(Place::Missing { .. })));
        // A piece gone from inside one line to inside a later one, with little typed: only three
        // lines are left to tell the rows by, and the one after the hole stands two rows higher
        // than it would (seen in FlowOra: the distance between rows was taken from it).
        let (n, later, end) = (at("boolean areAnagrams") + 2, at("spaces and convert") + 2, at(").toLowerCase") + 8);
        let page = Screen::new(&CODE[..n], &CODE[later..end]);
        assert_eq!(see(&page, end, true, None), Seen::At(Place::Inline { at: n }));
        // The rest of the cursor's line taken away, the lines below still there.
        let n = at("public static") + 6;
        let page = Screen::new(&CODE[..n], &CODE[at("\n\n        // Remove")..reached]);
        assert!(matches!(see(&page, reached, true, None), Seen::Unsure(_)));
    }

    #[test]
    fn lines_gone_right_above_the_last_line_typed() {
        // Typed up to the middle of the eighth line; the sixth and seventh are gone, and the
        // cursor is at the beginning of the eighth, which came up under the fifth.
        let reached = at("rCase();\n        str2");
        let (from, until) = (at("\n        // Remove"), at("        str1 = str1"));
        let page = Screen::new(&CODE[..from], &CODE[until..reached]);
        let code: Vec<char> = CODE.chars().collect();
        let missing = Seen::At(Place::Missing { at: from, until, over: reached - until, blank: false });
        assert_eq!(see(&page, reached, true, None), missing);
        // The same when the editor says the cursor's line and column.
        let known = Known { code: &code, reached, edited: true, moved: true, expect: None, base: None, cell: None, spot: Some(from) };
        assert_eq!(page.look(&known, true).seen, missing);
    }

    #[test]
    fn on_the_empty_line_under_the_code() {
        let reached = at("\n        str2 = str2");
        // At its beginning, and behind spaces the editor put on it: back up by one more than those.
        assert_eq!(see(&Screen::new(&format!("{}\n", &CODE[..reached]), ""), reached, false, None), Seen::At(Place::Past { at: reached, back: 1, under: true }));
        assert_eq!(see(&Screen::new(&format!("{}\n    ", &CODE[..reached]), ""), reached, false, None), Seen::At(Place::Past { at: reached, back: 5, under: true }));
    }

    #[test]
    fn other_text_before_the_cursor_is_not_the_code() {
        let reached = at("Arrays.sort(arr2)");
        let n = at("if (str1");
        let page = Screen::new(&format!("{}        something of my own here", &CODE[..n]), "");
        assert!(matches!(see(&page, reached, true, None), Seen::Unsure(_)));
    }

    #[test]
    fn an_emptied_line_with_spaces_left_over() {
        let reached = at("Arrays.sort(arr2)");
        let n = at("        char[] arr1");
        // The code's own indentation, as far as it goes.
        assert_eq!(see(&Screen::new(&format!("{}    ", &CODE[..n]), ""), reached, true, None), on(n + 4));
        // More spaces than the code has there: to be replaced.
        assert_eq!(see(&Screen::new(&format!("{}            ", &CODE[..n]), ""), reached, true, None), Seen::At(Place::On { at: n, blank: true }));
    }

    #[test]
    fn a_few_letters_only() {
        let code: Vec<char> = CODE.chars().collect();
        let base = Screen::new("", "").around();
        let known = |edited: bool, expect: Option<usize>| Known { code: &code, reached: 5, edited, moved: false, expect, base: Some(&base), cell: None, spot: None };
        // Two of five letters deleted; and all five there after a pause.
        assert_eq!(Screen::new("imp", "").look(&known(true, None), true).seen, on(3));
        assert_eq!(Screen::new("impor", "").look(&known(false, Some(5)), true).seen, on(5));
    }

    #[test]
    fn no_cursor_no_place() {
        let code: Vec<char> = CODE.chars().collect();
        let known = Known { code: &code, reached: 80, edited: false, moved: false, expect: None, base: None, cell: None, spot: None };
        assert!(matches!(Screen::new(&CODE[..80], "").look(&known, false).seen, Seen::Unsure(_)));
    }

    #[test]
    fn deleted_from_the_end_by_keys_the_cursor_is_at_the_end_of_what_is_left() {
        // The window ends just under the cursor's line: what follows cannot be seen, and need not.
        let code: Vec<char> = CODE.chars().collect();
        let (n, reached) = (at("return false") + 4, at("Arrays.sort(arr2)"));
        let mut page = Screen::new(&CODE[..n], "");
        page.height = TOP + 12.0 * PITCH + 30.0;
        let known = |moved: bool| Known { code: &code, reached, edited: true, moved, expect: None, base: None, cell: None, spot: None };
        assert_eq!(page.look(&known(false), true).seen, on(n));
    }

    #[test]
    fn the_cursor_read_as_a_letter_is_not_one() {
        let caret = Caret { x: 100.0, top: 10.0, height: 24.0 };
        let word = |text: &str, x: f32, w: f32| Word { text: text.into(), x, y: 14.0, w, h: 16.0 };
        // After a word, before one, and inside one.
        assert_eq!(without_caret(&[word("toLowel", 42.0, 60.0)], caret), vec![word("toLowe", 42.0, 57.0)]);
        assert_eq!(without_caret(&[word("limport", 99.0, 57.0)], caret), vec![word("import", 102.0, 54.0)]);
        assert_eq!(without_caret(&[word("ret|urn", 71.0, 70.0)], caret), vec![word("ret", 71.0, 28.0), word("urn", 102.0, 39.0)]);
        // A word beside it that holds no such letter there, and words in other rows, stay.
        let others = [word("ublic", 110.0, 46.0), Word { y: 60.0, ..word("llll", 90.0, 30.0) }];
        assert_eq!(without_caret(&others, caret), others.to_vec());
    }

    #[test]
    fn far_along_a_long_line_with_little_else_on_the_page() {
        // The column is measured on the cursor's own line, not carried over from two short ones.
        let from = at("    public static");
        let code: String = CODE[from..].to_string();
        let chars: Vec<char> = code.chars().collect();
        let n = code.find("str2) {").unwrap();
        let page = Screen::new(&code[..n], "");
        let known = Known { code: &chars, reached: n + 20, edited: true, moved: false, expect: None, base: None, cell: None, spot: None };
        assert_eq!(page.look(&known, true).seen, on(n));
    }

    fn shot(w: usize, h: usize, draw: &[(usize, usize, usize, usize, u8)]) -> Shot {
        let mut px = vec![30u8; w * h * 4];
        for (x0, y0, x1, y1, v) in draw {
            for y in *y0..*y1 {
                for x in *x0..*x1 {
                    px[(y * w + x) * 4..(y * w + x) * 4 + 3].fill(*v);
                }
            }
        }
        Shot { w, h, px }
    }

    #[test]
    fn the_cursor_is_found_in_the_picture_by_its_shape() {
        // A cursor two pixels wide and a line high; a letter's stem (shorter); a guide line that
        // runs on through other rows (longer); a block (not thin); a faint line.
        let picture = shot(200, 120, &[(50, 40, 52, 64, 200), (80, 44, 82, 58, 220), (100, 10, 101, 110, 200), (120, 40, 140, 64, 200), (160, 40, 161, 64, 60)]);
        assert_eq!(picture.bars(20, 34), vec![Bar { x: 50, top: 40, height: 24 }]);
        // A letter of the cursor's own colour touching it on the left.
        let touched = shot(200, 120, &[(50, 40, 52, 64, 200), (44, 50, 50, 56, 200)]);
        assert_eq!(touched.bars(20, 34), vec![Bar { x: 50, top: 40, height: 24 }]);
    }

    #[test]
    fn what_is_drawn_in_a_place() {
        let picture = shot(200, 60, &[(50, 20, 58, 32, 210), (90, 22, 96, 30, 210)]);
        assert_eq!(picture.ink(40.0, 120.0, 18.0, 34.0), Some((50.0, 95.0)));
        assert_eq!(picture.ink(60.0, 88.0, 18.0, 34.0), None);
        assert_eq!(picture.ink(100.0, 200.0, 0.0, 60.0), None);
    }
}
