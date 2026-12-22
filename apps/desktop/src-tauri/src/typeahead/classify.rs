//! Tidying copied code, and telling code from ordinary text. Without Windows: tested below.
//!
//! The code-block Copy button and a selection inside a code block are code by where they come
//! from, and need no guessing. Only a copy made inside a chat website in ZHU is judged by its
//! text, and that judgement is strict: anything unsure counts as text and arms nothing (the
//! "Type the copied code" shortcut arms it anyway when the user means it).

/// The code as it should be typed: line breaks as "\n", no-break spaces as spaces, invisible
/// characters (zero-width spaces, byte-order marks) gone, blank lines and spaces at the end gone,
/// and the fence taken off when the whole text is one fenced block.
pub fn clean(text: &str) -> String {
    let mut out: String = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}'))
        .map(|c| if c == '\u{00A0}' || c == '\u{202F}' { ' ' } else { c })
        .collect();
    if let Some((code, _)) = unfence(&out) {
        out = code;
    }
    // Leading blank lines go too, but not the first line's own indentation.
    let blank_start = out.len() - out.trim_start_matches([' ', '\t', '\n']).len();
    if out[..blank_start].contains('\n') {
        let last_break = out[..blank_start].rfind('\n').unwrap_or(0);
        out = out[last_break + 1..].to_string();
    }
    out.truncate(out.trim_end().len());
    out
}

/// A text that is one fenced block (```lang … ```) as a whole: its code and language.
pub fn unfence(text: &str) -> Option<(String, Option<String>)> {
    let t = text.trim();
    let fence = if t.starts_with("```") { "```" } else if t.starts_with("~~~") { "~~~" } else { return None };
    let first_break = t.find('\n')?;
    let info = t[fence.len()..first_break].trim();
    if info.contains(fence) {
        return None;
    }
    let body = t[first_break + 1..].strip_suffix(fence)?;
    // A fence inside would mean several blocks with text between them.
    if body.lines().any(|l| l.trim_start().starts_with(fence)) {
        return None;
    }
    let language = info.split_whitespace().next().filter(|l| !l.is_empty()).map(str::to_lowercase);
    Some((body.strip_suffix('\n').unwrap_or(body).to_string(), language))
}

const KEYWORDS: &[&str] = &[
    "abstract", "async", "await", "break", "case", "catch", "class", "const", "continue", "def", "defer", "do", "elif", "else",
    "enum", "except", "export", "extends", "final", "finally", "fn", "for", "foreach", "from", "func", "function", "go",
    "goto", "if", "impl", "import", "include", "interface", "lambda", "let", "loop", "match", "mod", "module", "namespace",
    "new", "package", "pass", "private", "protected", "pub", "public", "raise", "require", "return", "static", "struct",
    "switch", "template", "throw", "trait", "try", "type", "typedef", "union", "unsafe", "use", "using", "val", "var",
    "void", "while", "with", "yield", "int", "long", "char", "bool", "boolean", "double", "float", "string", "auto",
    "SELECT", "FROM", "WHERE", "INSERT", "UPDATE", "DELETE", "CREATE", "ALTER", "DROP", "JOIN", "LEFT", "INNER",
    "GROUP", "ORDER", "HAVING", "VALUES", "SET", "WITH", "UNION", "LIMIT",
];

const OPERATORS: &[&str] = &[
    "==", "!=", "=>", "->", "::", "&&", "||", "+=", "-=", "*=", "/=", "<=", ">=", "++", "--", " = ", "()", "){", ") {", "[]",
    "</", "/>", "${", "#{", ":=", "<<", ">>", "...",
];

fn first_word(line: &str) -> &str {
    let t = line.trim_start();
    let end = t.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '#' || c == '@')).unwrap_or(t.len());
    &t[..end]
}

fn is_comment(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("//") || t.starts_with("/*") || t.starts_with("* ") || t.starts_with("*/") || t.starts_with("--") || t.starts_with("<!--")
        // "# " is a comment in Python and shells, and a heading in Markdown: it counts for neither.
        || t.starts_with("# ") || t == "#"
}

/// A name directly followed by "(": a call or a definition.
fn has_call(line: &str) -> bool {
    let b = line.as_bytes();
    (1..b.len()).any(|i| b[i] == b'(' && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
}

fn is_code_line(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    let word = first_word(t);
    let keyword = KEYWORDS.contains(&word) || word.starts_with('#') && word.len() > 1 || word.starts_with('@') && word.len() > 1;
    let ends = t.ends_with([';', '{', '}', '(', ')', '[', ']', ',']) || t.ends_with("=>") || t.ends_with('\\');
    // A colon closes a line of code only after a keyword (Python's "if x:", "def f():").
    let colon = t.ends_with(':') && (keyword || has_call(t));
    let operator = OPERATORS.iter().any(|op| t.contains(op));
    let indented_sign = (line.starts_with("  ") || line.starts_with('\t')) && t.contains(['(', ')', '=', '{', '}', ';', '[', ']']);
    let markup = t.starts_with('<') && t.ends_with('>');
    keyword && (t.len() > word.len() || ends) || ends || colon || operator || has_call(t) || indented_sign || markup
}

/// A sentence: mostly plain words, few signs, or a list item.
fn is_prose_line(line: &str) -> bool {
    let t = line.trim();
    let item = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("• ")).or_else(|| {
        let digits = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
        (digits > 0).then(|| t[digits..].strip_prefix(". ").or_else(|| t[digits..].strip_prefix(") "))).flatten()
    });
    let body = item.unwrap_or(t);
    let words: Vec<&str> = body.split_whitespace().collect();
    if words.is_empty() {
        return false;
    }
    let plain = words
        .iter()
        .filter(|w| {
            let w = w.trim_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' | '(' | ')' | '*' | '_'));
            !w.is_empty() && w.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '-')
        })
        .count();
    let sentence = words.len() >= 5 && plain * 10 >= words.len() * 8;
    let list_item = item.is_some() && words.len() >= 2 && plain * 10 >= words.len() * 6;
    sentence || list_item || t.starts_with("## ") || t.starts_with("### ")
}

/// Whether a text copied in a chat website is code, judged strictly. Two lines at least: a single
/// line ("npm install", a sentence with a semicolon) is too easy to get wrong.
pub fn looks_like_code(text: &str) -> bool {
    let t = text.replace("\r\n", "\n");
    if let Some((code, _)) = unfence(&t) {
        return !code.trim().is_empty();
    }
    // A fence inside means an answer with text around its code: that is text.
    if t.contains("```") {
        return false;
    }
    let lines: Vec<&str> = t.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 2 {
        return false;
    }
    // Comments read like sentences: they count for neither side.
    let rest: Vec<&&str> = lines.iter().filter(|l| !is_comment(l)).collect();
    if rest.is_empty() {
        return false;
    }
    let prose = rest.iter().filter(|l| is_prose_line(l) && !is_code_line(l)).count();
    let code = rest.iter().filter(|l| is_code_line(l)).count();
    let signs = t.chars().filter(|c| matches!(c, '(' | ')' | '{' | '}' | '[' | ']' | ';' | '=' | '<' | '>')).count();
    let visible = t.chars().filter(|c| !c.is_whitespace()).count().max(1);
    prose * 4 <= rest.len() && code * 10 >= rest.len() * 6 && signs * 100 >= visible * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_tidies_without_touching_the_code() {
        assert_eq!(clean("\r\n\r\n  x = 1\r\n  y\u{00A0}= 2\u{200B}\r\n\r\n"), "  x = 1\n  y = 2");
        assert_eq!(clean("```python\ndef f():\n    pass\n```"), "def f():\n    pass");
        assert_eq!(clean("\tindented first line"), "\tindented first line");
    }

    #[test]
    fn unfence_finds_one_block_only() {
        assert_eq!(unfence("```js\nlet a = 1;\n```"), Some(("let a = 1;".to_string(), Some("js".to_string()))));
        assert_eq!(unfence("```\nx\n```\ntext\n```\ny\n```"), None);
        assert_eq!(unfence("Some text\n```\nx\n```"), None);
    }

    #[test]
    fn code_is_code() {
        for code in [
            "def two_sum(nums, target):\n    seen = {}\n    for i, n in enumerate(nums):\n        if target - n in seen:\n            return [seen[target - n], i]\n        seen[n] = i",
            "function add(a, b) {\n  return a + b;\n}",
            "SELECT name, age\nFROM users\nWHERE age > 30\nORDER BY age;",
            "{\n  \"name\": \"zhu\",\n  \"version\": 1\n}",
            "#include <stdio.h>\nint main() {\n    printf(\"hi\");\n    return 0;\n}",
            "public class A {\n    // a comment that reads like a sentence of plain words\n    private int x;\n}",
            "<div class=\"a\">\n  <span>Hello</span>\n</div>",
            "fn main() {\n    let v: Vec<i32> = Vec::new();\n    println!(\"{:?}\", v);\n}",
            "```\nanything\nat all\n```",
        ] {
            assert!(looks_like_code(code), "should be code:\n{code}");
        }
    }

    #[test]
    fn text_is_not_code() {
        for text in [
            "Use a hash map to remember the numbers you have seen.\nThen walk the list once, which is O(n) time.",
            "- Use a hash map\n- Walk the list once\n- Return the pair",
            "Hi Dana,\nThanks for the call today. I will send the notes tomorrow.\nBest, Kim",
            "npm install zhu",
            "Here is the answer:\n```python\nprint(1)\n```\nIt prints one.",
            "1. Sort the array first.\n2. Then use two pointers from both ends.",
            "## Approach\nWe keep a running total and compare it with the best so far.",
            "",
        ] {
            assert!(!looks_like_code(text), "should be text:\n{text}");
        }
    }
}
