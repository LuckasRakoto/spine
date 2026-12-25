use super::completion::*;
use super::*;

#[test]
fn long_lines_break_at_the_last_space() {
    let brk_at = |t: &str, cursor, cols| break_long_line(t, cursor, cols).map(|b| (b.apply(t), b.moved(cursor)));
    let brk = |t: &str, cols| brk_at(t, t.len(), cols);
    // Fits: nothing to do. No space: nothing to do.
    assert_eq!(brk("short line", 20), None);
    assert_eq!(brk("averyveryverylongword", 10), None);
    // Breaks at the last space within the width; the cursor stays at the end.
    let (t, c) = brk("one two three four", 13).unwrap();
    assert_eq!(t, "one two three\nfour");
    assert_eq!(c, t.len());
    // The space just typed at the edge: a new, empty line to type on.
    let (t, c) = brk("one two three ", 13).unwrap();
    assert_eq!((t.as_str(), c), ("one two three\n", 14));
    // Indentation is kept.
    assert_eq!(brk("  \\item one two three", 15).unwrap().0, "  \\item one two\n  three");
    // A comment continues as a comment, whether it starts the line or not.
    assert_eq!(brk("% one two three four", 15).unwrap().0, "% one two three\n% four");
    assert_eq!(brk("Text here % note that goes on", 22).unwrap().0, "Text here % note that\n% goes on");
    // ... but text before the comment breaks as text, and \% isn't a comment.
    assert_eq!(brk("one two three % note", 10).unwrap().0, "one two\nthree % note");
    assert_eq!(brk("costs 5\\% more than that", 15).unwrap().0, "costs 5\\% more\nthan that");
    // Only the line with the cursor; others are left alone.
    let text = "first line is long enough\nshort";
    assert_eq!(break_long_line(text, text.len(), 10), None);
    // Accents count as one character each.
    assert_eq!(brk("été déjà là bas", 11).unwrap().0, "été déjà là\nbas");
    // A cursor before the break doesn't move; after it, it follows its text.
    let (t, c) = brk_at("aaa bbb ccc", 1, 8).unwrap();
    assert_eq!((t.as_str(), c), ("aaa bbb\nccc", 1));
    let (t, c) = brk_at("aaa bbb ccc", 10, 8).unwrap();
    assert_eq!(&t[c..], "c");
}

#[test]
fn a_tab_counts_as_wide_as_it_is_drawn() {
    let width = |c| if c == '\t' { 4.0 } else { 1.0 };
    let fit = |t: &str, w| chars_that_fit(t, t.len(), w, width);
    assert_eq!(fit("one two", 10.0), 7, "all of it");
    assert_eq!(fit("one two three", 10.0), 10);
    assert_eq!(fit("\t\tone two", 10.0), 4);
    // Only the line with the cursor counts.
    assert_eq!(chars_that_fit("\t\t\t\nabc\n\t\t\t", 5, 5.0, width), 3);
}

#[test]
fn char_byte_conversion() {
    let s = "aé😀b";
    assert_eq!(char_to_byte(s, 0), 0);
    assert_eq!(char_to_byte(s, 2), 3);
    assert_eq!(char_to_byte(s, 3), 7);
    assert_eq!(char_to_byte(s, 99), s.len());
    assert_eq!(byte_to_char(s, 7), 3);
}

#[test]
fn lines() {
    let s = "one\ntwo\nthree";
    assert_eq!(line_start_byte(s, 1), 0);
    assert_eq!(line_start_byte(s, 2), 4);
    assert_eq!(line_start_byte(s, 3), 8);
    assert_eq!(line_start_byte(s, 10), s.len());
    assert_eq!(line_of_byte(s, 0), 1);
    assert_eq!(line_of_byte(s, 5), 2);
    assert_eq!(line_of_byte(s, 999), 3);
}

#[test]
fn find_wraps_and_respects_case() {
    let s = "Foo bar foo";
    assert_eq!(find(s, "foo", 0, false, false), Some(0..3));
    assert_eq!(find(s, "foo", 1, false, false), Some(8..11));
    assert_eq!(find(s, "foo", 9, false, false), Some(0..3), "wraps around");
    assert_eq!(find(s, "foo", 0, true, false), Some(8..11));
    assert_eq!(find(s, "foo", 8, false, true), Some(0..3));
    assert_eq!(find(s, "", 0, false, false), None);
    assert_eq!(find(s, "zzz", 0, false, false), None);
    assert_eq!(count_matches(s, "FOO", false), 2);
}

#[test]
fn replace_all_counts() {
    assert_eq!(replace_all("a-b-c", "-", "+", true), ("a+b+c".into(), 2));
    assert_eq!(replace_all("Aa", "a", "x", false), ("xx".into(), 2));
    assert_eq!(replace_all("aaa", "aa", "b", true), ("ba".into(), 1));
    assert_eq!(replace_all("abc", "", "x", true), ("abc".into(), 0));
    assert_eq!(replace_all("x", "x", "xx", true), ("xx".into(), 1), "no infinite loop");
}

#[test]
fn completion_contexts() {
    let t = "see \\cite{smi";
    assert_eq!(completion_context(t, t.len()), Some((CompletionKind::Cite, 10, "smi".into())));
    let t = "\\citep[p.~2][]{a, b";
    let (k, start, p) = completion_context(t, t.len()).unwrap();
    assert_eq!((k, p.as_str()), (CompletionKind::Cite, "b"));
    assert_eq!(&t[start..], "b");
    let t = "\\cref{fig:";
    assert_eq!(completion_context(t, t.len()).unwrap().0, CompletionKind::Ref);
    let t = "\\begin{fig";
    assert_eq!(completion_context(t, t.len()).unwrap(), (CompletionKind::Environment, 7, "fig".into()));
    assert_eq!(completion_context("\\cite{done} more", 16), None);
    assert_eq!(completion_context("\\textbf{bold", 12), None);
    assert_eq!(completion_context("line one \\cite{\nnext", 20), None, "only the current line");
    let t = "\\cite{}";
    assert_eq!(completion_context(t, 6), Some((CompletionKind::Cite, 6, String::new())));
}

#[test]
fn command_contexts() {
    assert_eq!(command_context("see \\fr", 7), Some((4, "\\fr".into())));
    assert_eq!(command_context("\\textbf{a \\emp", 14), Some((10, "\\emp".into())));
    assert_eq!(command_context("\\frac", 3), None, "inside a word");
    assert_eq!(command_context("a \\\\fr", 6), None, "a line break, then letters");
    assert_eq!(command_context("% \\fr", 5), None, "in a comment");
    assert_eq!(command_context("50\\% \\fr", 8), Some((5, "\\fr".into())), "an escaped % isn't a comment");
    assert_eq!(command_context("\\", 1), None);
    assert_eq!(command_context("\\usepackage{siu", 15), None);
    let t = "\\usepackage[utf8]{inputenc, ams";
    assert_eq!(completion_context(t, t.len()), Some((CompletionKind::Package, t.len() - 3, "ams".into())));
}

#[test]
fn command_candidates_by_prefix() {
    let cmds = crate::packages::commands_for(["booktabs"]);
    let names = |typed: &str| command_candidates(&cmds, typed, 8).iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names("\\topr"), vec!["\\toprule"]);
    assert!(names("\\se").starts_with(&["\\section".to_string()]), "{:?}", names("\\se"));
    // a whole name: nothing, so Enter is a new line
    assert!(names("\\toprule").is_empty());
    // matching case first: \Delta before \delta for \D
    assert_eq!(names("\\D")[0], "\\Delta");
    assert!(names("\\D").contains(&"\\delta".to_string()));
}

#[test]
fn applying_completions() {
    let t = "see \\cite{va";
    let (out, c) = apply_completion(t, CompletionKind::Cite, 10, "va", "vaswani2017");
    assert_eq!(out, "see \\cite{vaswani2017}");
    assert_eq!(c, out.len());
    // existing closing brace is reused
    let (out, _) = apply_completion("\\cite{a, b}", CompletionKind::Cite, 9, "b", "bengio");
    assert_eq!(out, "\\cite{a, bengio}");
    // environments get an \end and the cursor lands on the empty body line
    let t = "  \\begin{fig";
    let (out, c) = apply_completion(t, CompletionKind::Environment, 9, "fig", "figure");
    assert_eq!(out, "  \\begin{figure}\n    \n  \\end{figure}");
    assert_eq!(&out[..c], "  \\begin{figure}\n    ");
    // \end{ completion doesn't add another \end
    let (out, _) = apply_completion("\\end{fig", CompletionKind::Environment, 5, "fig", "figure");
    assert_eq!(out, "\\end{figure}");
}

#[test]
fn candidate_filtering_prefers_prefix() {
    let items = vec![
        ("bengio2009".to_string(), "Learning deep".to_string()),
        ("smith2020".to_string(), "Bayesian".to_string()),
        ("ben2021".to_string(), String::new()),
    ];
    let r: Vec<&str> = filter_candidates(&items, "ben", 10).iter().map(|x| x.0.as_str()).collect();
    assert_eq!(r, vec!["bengio2009", "ben2021"]);
    let r: Vec<&str> = filter_candidates(&items, "bayes", 10).iter().map(|x| x.0.as_str()).collect();
    assert_eq!(r, vec!["smith2020"], "matches descriptions too");
    assert_eq!(filter_candidates(&items, "", 2).len(), 2);
}

#[test]
fn documents_save_and_reload() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.tex");
    std::fs::write(&p, "one\r\ntwo").unwrap();
    let mut ed = Editor::new(14.0, true, true);
    let i = ed.open(&p, "a.tex".into()).unwrap();
    assert_eq!(ed.docs[i].text, "one\ntwo", "CRLF normalised");
    assert_eq!(ed.open(&p, "a.tex".into()).unwrap(), i, "no duplicate tabs");
    ed.docs[i].cursor = 3;
    ed.insert_at_cursor("!");
    assert!(ed.any_dirty());
    assert!(ed.save_all().is_empty());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "one!\ntwo");
    assert!(!ed.any_dirty());
    // external change is picked up when there are no local edits
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "changed").unwrap();
    let reloaded = ed.reload_changed_files();
    if !reloaded.is_empty() {
        assert_eq!(ed.docs[i].text, "changed");
    }
}

#[test]
fn closing_tabs_updates_active() {
    let dir = tempfile::tempdir().unwrap();
    let mut ed = Editor::new(14.0, true, true);
    for n in ["a", "b", "c"] {
        let p = dir.path().join(format!("{n}.tex"));
        std::fs::write(&p, n).unwrap();
        ed.open(&p, n.into()).unwrap();
    }
    assert_eq!(ed.active, Some(2));
    ed.close(0);
    assert_eq!(ed.active, Some(1));
    ed.close(1);
    assert_eq!(ed.active, Some(0));
    ed.docs[0].dirty = true;
    ed.request_close(0);
    assert_eq!(ed.confirm_close, Some(0), "dirty tabs ask first");
    ed.close(0);
    assert_eq!(ed.active, None);
}

/// `continue_item` on text with `|` as the cursor, giving the result with `|`.
fn enter(s: &str) -> Option<String> {
    let at = s.find('|').unwrap();
    let text = s.replacen('|', "", 1);
    continue_item(&text, at).map(|(t, c)| format!("{}|{}", &t[..c], &t[c..]))
}

/// Tab on `s`, whose selection is between « and » (or a caret at |),
/// shown the same way.
fn tab(s: &str, outdent: bool, spaces: Option<usize>) -> String {
    let s = s.replace('|', "«»");
    let a = s.find('«').unwrap();
    let text = s.replace(['«', '»'], "");
    let b = s.find('»').unwrap() - '«'.len_utf8();
    let (t, r) = indent(&text, a..b, outdent, spaces);
    if r.is_empty() { format!("{}|{}", &t[..r.start], &t[r.start..]) } else { format!("{}«{}»{}", &t[..r.start], &t[r.clone()], &t[r.end..]) }
}

#[test]
fn tab_inserts_a_tab_or_spaces_to_the_next_level() {
    assert_eq!(tab("a|b", false, None), "a\t|b");
    assert_eq!(tab("|x", false, Some(4)), "    |x");
    assert_eq!(tab("ab|c", false, Some(4)), "ab  |c", "to the next multiple of 4");
    assert_eq!(tab("  |x", false, Some(2)), "    |x");
    assert_eq!(tab("\t|x", false, Some(4)), "\t    |x", "a tab is 4 columns wide");
    assert_eq!(tab("a«bc»d", false, Some(2)), "a |d", "a selection within a line is replaced");
}

#[test]
fn tab_and_shift_tab_indent_the_selected_lines() {
    let doc = "\\begin{itemize}\n\\item one\n\n\\item two\n\\end{itemize}";
    // From the start of a line to the start of another: that one is left alone.
    assert_eq!(
        tab("\\begin{itemize}\n«\\item one\n\n\\item two\n»\\end{itemize}", false, Some(2)),
        "\\begin{itemize}\n«  \\item one\n\n  \\item two\n»\\end{itemize}",
        "blank lines get no trailing spaces"
    );
    assert_eq!(tab("\\begin{itemize}\n\\item o«ne\n\n\\item t»wo\n\\end{itemize}", false, None), "\\begin{itemize}\n\t\\item o«ne\n\n\t\\item t»wo\n\\end{itemize}");
    // Shift+Tab undoes it.
    let indented = "\\begin{itemize}\n«  \\item one\n\n  \\item two\n»\\end{itemize}";
    assert_eq!(tab(indented, true, Some(2)), doc.replacen("\\item one", "«\\item one", 1).replacen("\\end", "»\\end", 1));
    // On one line, wherever the caret is; the caret moves with the text.
    assert_eq!(tab("    \\item t|wo", true, Some(2)), "  \\item t|wo");
    assert_eq!(tab("\t\\item |two", true, Some(4)), "\\item |two", "a tab is one level");
    assert_eq!(tab(" | \\item two", true, Some(4)), "|\\item two", "a caret in the removed indentation goes to its start");
    assert_eq!(tab(" \\item |two", true, Some(4)), "\\item |two", "less than a level: what there is");
    assert_eq!(tab("\\item |two", true, Some(4)), "\\item |two", "nothing to take away");
    assert_eq!(tab("      \\item |two", true, None), "  \\item |two", "with tabs, a level of spaces is 4");
}

#[test]
fn indentation_guides_follow_the_text() {
    let text = "\\begin{itemize}\n  \\item one\n\n  \\begin{enumerate}\n    \\item a\n  \\end{enumerate}\n\\end{itemize}\n";
    let (levels, unit) = indent_levels(text, 4);
    assert_eq!(unit, 2, "the file's own step, not the setting");
    assert_eq!(levels, vec![0, 2, 2, 2, 4, 2, 0, 0], "the blank line continues its block");
    let (levels, unit) = indent_levels("a\n\tb\n\t\tc\n", 2);
    assert_eq!((levels, unit), (vec![0, 4, 8, 0], 4), "a tab is 4 columns");
    assert_eq!(indent_levels("no indentation\n", 3).1, 3, "nothing to go by: the setting");
    assert_eq!(indent_levels("a\n b\n", 2).1, 2, "one-space alignment isn't a level");
}

#[test]
fn enter_in_a_list_item_starts_the_next() {
    let list = |body: &str| format!("\\begin{{itemize}}\n{body}\n\\end{{itemize}}");
    // At the end of an item, keeping its indent.
    assert_eq!(enter(&list("  \\item First|")), Some(list("  \\item First\n  \\item |")));
    // In the middle: the rest moves into the new item.
    assert_eq!(enter(&list("\\item First second|")), Some(list("\\item First second\n\\item |")));
    assert_eq!(enter(&list("\\item First |second")), Some(list("\\item First\n\\item |second")));
    // \item[label] and enumerate work too; the new item has no label.
    assert_eq!(enter("\\begin{description}\n\\item[A] x|"), Some("\\begin{description}\n\\item[A] x\n\\item |".into()));
    // A line continuing an item (as the automatic line break makes).
    assert_eq!(enter(&list("  \\item A long item\n    that goes on|")), Some(list("  \\item A long item\n    that goes on\n  \\item |")));
    assert_eq!(enter(&list("\\item a\n% a comment\nmore|")), Some(list("\\item a\n% a comment\nmore\n\\item |")));
}

#[test]
fn enter_on_an_empty_item_leaves_the_list() {
    assert_eq!(enter("\\begin{itemize}\n\\item a\n  \\item |\n\\end{itemize}"), Some("\\begin{itemize}\n\\item a\n|\n\\end{itemize}".into()));
    assert_eq!(enter("\\item a\n\\item|"), Some("\\item a\n|".into()));
}

#[test]
fn enter_outside_an_item_is_a_plain_new_line() {
    assert_eq!(enter("Some text|"), None);
    assert_eq!(enter("\\begin{itemize}|"), None);
    assert_eq!(enter("\\item a\n\\end{itemize}|"), None, "on the \\end line");
    assert_eq!(enter("\\item a\n\\end{itemize}\nAfter the list|"), None);
    assert_eq!(enter("\\item a\n\nNew paragraph|"), None);
    assert_eq!(enter("\\itemsep 2pt|"), None);
    assert_eq!(enter("\\begin{itemize}\n|\\item a"), None, "before the \\item");
    assert_eq!(enter("\\begin{itemize}\n\\it|em a"), None, "inside the \\item");
    assert_eq!(enter("\\item a\n   |text"), None, "nothing before the cursor on the line");
}

#[test]
fn figures_go_on_a_line_of_their_own_in_the_body() {
    use super::figure::{figure_spot, names_images};
    let text = "\\documentclass{a}\n% \\begin{document}\n\\begin{document}\nSome words.\n\n\\begin{figure}\n  x\n\\end{figure}\n\\end{document}\nend";
    let mut ed = Editor::new(14.0, true, true);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.tex");
    std::fs::write(&path, text).unwrap();
    ed.open(&path, "a.tex".into()).unwrap();
    let mut insert = |cursor: usize| {
        let doc = ed.active_doc_mut().unwrap();
        doc.text = text.into();
        doc.cursor = cursor;
        let spot = ed.figure_spot().ok()?;
        ed.insert_figure(spot, "FIG");
        Some((ed.active_doc().unwrap().text.clone(), spot.in_figure))
    };
    let at = |s: &str| text.find(s).unwrap();
    // In a sentence: after its line. On a blank line: right there.
    assert_eq!(insert(at("words")), Some((text.replace("words.\n", "words.\nFIG\n"), false)));
    assert_eq!(insert(at("\n\n") + 1), Some((text.replace("words.\n\n", "words.\nFIG\n"), false)));
    // In a figure, with its indentation; after it, a new one.
    assert_eq!(insert(at("  x")), Some((text.replace("  x\n", "  x\n  FIG\n"), true)));
    assert!(!insert(at("\\end{figure}")).unwrap().1);
    // Not in the preamble, nor after the end.
    assert_eq!(insert(0), None);
    assert_eq!(insert(text.len()), None);
    // A chapter has neither.
    assert!(figure_spot("", 0).is_some() && figure_spot("Été", 1).is_some());

    assert!(names_images("plot.png\nb.JPG") && !names_images("see plot.png\nand more") && !names_images(" "));
}
