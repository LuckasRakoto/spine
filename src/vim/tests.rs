use super::*;

/// Run keys (vim notation: <Esc>, <CR>, <BS>, <C-r>) on `text` with the
/// cursor at `|`; returns the text with `|` at the final cursor.
fn run(start: &str, keys: &str) -> String {
    run_full(start, keys).0
}

fn run_full(start: &str, keys: &str) -> (String, Vim, Vec<Effect>) {
    let cur = start.find('|').expect("cursor marker");
    let mut text = start.replacen('|', "", 1);
    let mut vim = Vim::new();
    let mut buf = Buffer { text: &mut text, cursor: cur };
    let mut fx = Vec::new();
    let mut rest = keys;
    while !rest.is_empty() {
        let (k, n) = if let Some(r) = rest.strip_prefix("<Esc>") {
            (Key::Esc, rest.len() - r.len())
        } else if let Some(r) = rest.strip_prefix("<CR>") {
            (Key::Enter, rest.len() - r.len())
        } else if let Some(r) = rest.strip_prefix("<BS>") {
            (Key::Backspace, rest.len() - r.len())
        } else if let Some(r) = rest.strip_prefix("<C-") {
            (Key::Ctrl(r.chars().next().unwrap()), 5)
        } else {
            let c = rest.chars().next().unwrap();
            (Key::Char(c), c.len_utf8())
        };
        rest = &rest[n..];
        if vim.mode == Mode::Insert && vim.command.is_none() {
            match k {
                Key::Char(c) => {
                    buf.text.insert(buf.cursor, c);
                    buf.cursor += c.len_utf8();
                    continue;
                }
                Key::Backspace => {
                    let p = prev_char(buf.text, buf.cursor);
                    buf.text.replace_range(p..buf.cursor, "");
                    buf.cursor = p;
                    continue;
                }
                _ => {}
            }
        }
        fx.extend(vim.key(&mut buf, k));
    }
    let cur = buf.cursor;
    let mut out = text.clone();
    out.insert(cur, '|');
    (out, vim, fx)
}

#[test]
fn basic_motions() {
    assert_eq!(run("|hello world", "w"), "hello |world");
    assert_eq!(run("|hello world", "e"), "hell|o world");
    assert_eq!(run("hello |world", "b"), "|hello world");
    assert_eq!(run("he|llo", "$"), "hell|o");
    assert_eq!(run("  he|llo", "0"), "|  hello");
    assert_eq!(run("  he|llo", "^"), "  |hello");
    assert_eq!(run("|abc", "3l"), "ab|c", "l stops at the last char");
    assert_eq!(run("\\section{|Intro}", "b"), "\\section|{Intro}");
    assert_eq!(run("|a.b c", "w"), "a|.b c", "punctuation is its own word");
    assert_eq!(run("|x\ny\nz", "G"), "x\ny\n|z");
    assert_eq!(run("x\ny\n|z", "gg"), "|x\ny\nz");
    assert_eq!(run("|x\ny\nz", "2G"), "x\n|y\nz");
    assert_eq!(run("|x\ny\nz", ":3<CR>"), "x\ny\n|z");
}

#[test]
fn vertical_motion_keeps_the_column() {
    assert_eq!(run("abc|def\nx\nabcdef", "j"), "abcdef\n|x\nabcdef");
    assert_eq!(run("abc|def\nx\nabcdef", "jj"), "abcdef\nx\nabc|def");
    assert_eq!(run("abcdef\nx\nabc|def", "2k"), "abc|def\nx\nabcdef");
}

#[test]
fn find_and_brackets() {
    assert_eq!(run("|\\cite{a,b}", "f,"), "\\cite{a|,b}");
    assert_eq!(run("|\\cite{a,b}", "t,"), "\\cite{|a,b}");
    assert_eq!(run("\\cite{a,b|}", "F{"), "\\cite|{a,b}");
    assert_eq!(run("|a,b,c", "f,;"), "a,b|,c");
    assert_eq!(run("|\\frac{a}{b}", "%"), "\\frac{a|}{b}");
    assert_eq!(run("\\frac{a|}{b}", "%"), "\\frac|{a}{b}");
}

#[test]
fn operators_with_motions() {
    assert_eq!(run("|hello world", "dw"), "|world");
    assert_eq!(run("|hello world", "cwbye<Esc>"), "by|e world");
    assert_eq!(run("hello |world", "d$"), "hello| ", "cursor moves back onto the line");
    assert_eq!(run("|one two three", "d2w"), "|three");
    assert_eq!(run("|one two three", "2dw"), "|three");
    assert_eq!(run("|\\cite{key}", "dt}"), "|}");
    assert_eq!(run("\\emph{so|me text}", "di{"), "\\emph{|}");
    assert_eq!(run("\\emph{so|me text}", "ci{new<Esc>"), "\\emph{ne|w}");
    assert_eq!(run("\\emph{so|me text}", "da{"), "\\emp|h");
    assert_eq!(run("say \"he|llo\" now", "ci\"bye<Esc>"), "say \"by|e\" now");
    assert_eq!(run("a fo|o b", "diw"), "a | b");
    assert_eq!(run("a fo|o b", "daw"), "a |b");
    assert_eq!(run("last |word", "dw"), "last| ", "dw at the end of a line");
}

#[test]
fn line_operators() {
    assert_eq!(run("a\n|b\nc", "dd"), "a\n|c");
    assert_eq!(run("a\n|b\nc", "2dd"), "|a", "deleting the last lines takes the newline before");
    assert_eq!(run("|a\nb\nc", "yyp"), "a\n|a\nb\nc");
    assert_eq!(run("|a\nb", "yyjp"), "a\nb\n|a");
    assert_eq!(run("a\n|b\nc", "ddP"), "a\n|b\nc");
    assert_eq!(run("  |foo\nbar", "ccnew<Esc>"), "  ne|w\nbar", "cc keeps the indent");
    assert_eq!(run("|a\nb", ">>"), "  |a\nb");
    assert_eq!(run("  |a\nb", "<<"), "|a\nb");
    assert_eq!(run("|a\nb\nc", "dj"), "|c");
    assert_eq!(run("a\nb\n|c", "dk"), "|a");
    assert_eq!(run("|one\ntwo", "J"), "one| two");
    assert_eq!(run("|x\ny", "Yp"), "x\n|x\ny");
}

#[test]
fn single_char_commands() {
    assert_eq!(run("|abc", "x"), "|bc");
    assert_eq!(run("|abc", "2x"), "|c");
    assert_eq!(run("ab|c", "x"), "a|b");
    assert_eq!(run("a|bc", "X"), "|bc");
    assert_eq!(run("|abc", "rz"), "|zbc");
    assert_eq!(run("|abc", "~~"), "AB|c");
    assert_eq!(run("|abc def", "D"), "|");
    assert_eq!(run("a|bc def", "Cx<Esc>"), "a|x");
    assert_eq!(run("|abc", "sX<Esc>"), "|Xbc");
    assert_eq!(run("|abc", "xp"), "b|ac");
    assert_eq!(run("|Hello", "gUiw"), "|HELLO");
    assert_eq!(run("|Hello", "guu"), "|hello");
}

#[test]
fn insert_commands() {
    assert_eq!(run("a|bc", "iX<Esc>"), "a|Xbc");
    assert_eq!(run("a|bc", "aX<Esc>"), "ab|Xc");
    assert_eq!(run("  a|bc", "IX<Esc>"), "  |Xabc");
    assert_eq!(run("a|bc", "AX<Esc>"), "abc|X");
    assert_eq!(run("  a|b\nc", "oX<Esc>"), "  ab\n  |X\nc", "o keeps the indent");
    assert_eq!(run("a|b\nc", "OX<Esc>"), "|X\nab\nc");
    assert_eq!(run("|ab", "iX<BS>Y<Esc>"), "|Yab");
}

#[test]
fn visual_mode() {
    assert_eq!(run("|hello world", "vey"), "|hello world");
    assert_eq!(run("|hello world", "vexp"), " hell|oworld");
    assert_eq!(run("|hello world", "ved"), "| world");
    assert_eq!(run("a\n|b\nc\nd", "Vjd"), "a\n|d");
    assert_eq!(run("a\n|b\nc", "Vy<Esc>P"), "a\n|b\nb\nc");
    assert_eq!(run("|ab\ncd", "Vj>"), "  |ab\n  cd");
    assert_eq!(run("|ab", "v<Esc>"), "|ab");
    assert_eq!(run("x \\emph{so|me} y", "vi{d"), "x \\emph{|} y");
    assert_eq!(run("|abc", "vlU"), "|ABc");
}

#[test]
fn visual_selection_ranges() {
    let (_, vim, _) = run_full("|hello", "vll");
    let mut t = "hello".to_string();
    let b = Buffer { text: &mut t, cursor: 2 };
    assert_eq!(vim.selection(b.text, b.cursor), Some(0..3));
    assert!(vim.status().contains("VISUAL"));
}

#[test]
fn search() {
    assert_eq!(run("|a foo b foo", "/foo<CR>"), "a |foo b foo");
    assert_eq!(run("|a foo b foo", "/foo<CR>n"), "a foo b |foo");
    assert_eq!(run("|a foo b foo", "/foo<CR>nn"), "a |foo b foo", "wraps around");
    assert_eq!(run("a foo b |foo", "?foo<CR>"), "a |foo b foo");
    assert_eq!(run("|foo x foo", "*"), "foo x |foo");
    assert_eq!(run("|a", "/zz<CR>"), "|a", "not found: stay");
}

#[test]
fn ex_commands_and_effects() {
    let (_, _, fx) = run_full("|a", ":w<CR>");
    assert_eq!(fx, vec![Effect::Save]);
    let (_, _, fx) = run_full("|a", ":wq<CR>");
    assert_eq!(fx, vec![Effect::SaveAndClose]);
    let (_, _, fx) = run_full("|a", ":q<CR>");
    assert_eq!(fx, vec![Effect::Close]);
    let (_, _, fx) = run_full("|a", ":foo<CR>");
    assert!(matches!(&fx[0], Effect::Message(m) if m.contains("foo")));
    let (_, _, fx) = run_full("|a", "u<C-r>");
    assert_eq!(fx, vec![Effect::Undo, Effect::Redo]);
    let (_, _, fx) = run_full("|word", "yiw");
    assert_eq!(fx, vec![Effect::Yanked("word".into())]);
    let (_, vim, _) = run_full("|a", ":w");
    assert_eq!(vim.status(), ":w");
    let (out, vim, _) = run_full("|a", ":<Esc>x");
    assert!(vim.command.is_none());
    assert_eq!(out, "|");
}

#[test]
fn status_shows_mode_and_pending_keys() {
    let (_, vim, _) = run_full("|a b", "2d");
    assert_eq!(vim.status(), "-- NORMAL --  2d");
    let (_, vim, _) = run_full("|a b", "d2");
    assert_eq!(vim.pending(), "d2");
    let (_, vim, _) = run_full("|a b", "ci");
    assert_eq!(vim.pending(), "ci");
    let (_, vim, _) = run_full("|a", "i");
    assert_eq!(vim.status(), "-- INSERT --");
    let (_, vim, _) = run_full("|a", "3");
    assert_eq!(vim.status(), "-- NORMAL --  3");
}

#[test]
fn put_uses_the_system_clipboard() {
    let mut vim = Vim::new();
    let mut text = String::from("ab");
    let mut buf = Buffer { text: &mut text, cursor: 0 };
    vim.set_clipboard("XY");
    assert!(vim.wants_put(Key::Char('p')));
    vim.key(&mut buf, Key::Char('p'));
    assert_eq!(text, "aXYb");
    // Copied lines (Windows line endings too) paste below the line.
    let mut text = String::from("one\ntwo");
    let mut buf = Buffer { text: &mut text, cursor: 0 };
    vim.set_clipboard("new\r\n");
    vim.key(&mut buf, Key::Char('p'));
    assert_eq!(text, "one\nnew\ntwo");
    // The clipboard holding vim's own yank keeps it linewise.
    let mut text = String::from("last");
    let mut buf = Buffer { text: &mut text, cursor: 0 };
    for c in "yy".chars() {
        vim.key(&mut buf, Key::Char(c));
    }
    vim.set_clipboard("last");
    vim.key(&mut buf, Key::Char('p'));
    // `rp` replaces with p; it doesn't paste.
    vim.key(&mut buf, Key::Char('r'));
    assert!(!vim.wants_put(Key::Char('p')));
    assert_eq!(text, "last\nlast");
}

#[test]
fn unicode_is_safe() {
    assert_eq!(run("|été là", "w"), "été |là");
    assert_eq!(run("é|tà", "x"), "é|à");
    assert_eq!(run("|ünï", "$"), "ün|ï");
    assert_eq!(run("|ü\nö", "ddp"), "ö\n|ü");
    assert_eq!(run("|a", "rü"), "|ü");
}

#[test]
fn edge_cases_dont_panic() {
    for keys in ["dd", "x", "p", "J", "dw", "de", "db", "d$", "cc<Esc>", "G", "gg", "%", "}", "{", "D", ">>", "<<", "vd", "Vd", "yyP", "fa", "ta;", "Fa,", "ciw", "di(", "da\"", "100j", "100k", "5x", "/x<CR>n"] {
        for start in ["|", "|a", "|\n", "a\n|", "|\n\n", "x|y\n\nz"] {
            let _ = run(start, keys);
        }
    }
}

#[test]
fn paragraphs() {
    assert_eq!(run("|a\nb\n\nc\n\nd", "}"), "a\nb\n|\nc\n\nd");
    assert_eq!(run("|a\nb\n\nc\n\nd", "}}"), "a\nb\n\nc\n|\nd");
    assert_eq!(run("a\n\nc\n|d", "{"), "a\n|\nc\nd");
}
