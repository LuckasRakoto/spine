use super::*;

#[test]
fn parses_status_with_branch_tracking_and_renames() {
    let out = "## main...origin/main [ahead 2, behind 1]\0 M chapters/intro.tex\0A  new.tex\0R  b.tex\0a.tex\0?? notes/idea.txt\0UU main.tex\0";
    let st = parse_status(out);
    assert_eq!(st.branch.as_deref(), Some("main"));
    assert_eq!(st.upstream.as_deref(), Some("origin/main"));
    assert_eq!((st.ahead, st.behind), (2, 1));
    assert!(!st.unborn);
    assert_eq!(st.changes.len(), 5);
    let r = &st.changes[2];
    assert_eq!((r.path.as_str(), r.from.as_deref()), ("b.tex", Some("a.tex")));
    assert!(st.changes[0].is_unstaged() && !st.changes[0].is_staged());
    assert!(st.changes[1].is_staged() && !st.changes[1].is_unstaged());
    assert!(st.changes[3].is_untracked() && st.changes[3].letter(false) == 'U');
    assert!(st.changes[4].is_conflicted() && !st.changes[4].is_staged());
    assert_eq!(st.staged().count(), 2);
    assert_eq!(st.unstaged().count(), 3);
}

#[test]
fn parses_unusual_branch_headers() {
    let st = parse_status("## No commits yet on main\0?? a.tex\0");
    assert!(st.unborn);
    assert_eq!(st.branch.as_deref(), Some("main"));
    let st = parse_status("## HEAD (no branch)\0");
    assert_eq!(st.branch, None);
    let st = parse_status("## feature/x\0");
    assert_eq!(st.branch.as_deref(), Some("feature/x"));
    assert_eq!(st.upstream, None);
    let st = parse_status("## main...origin/main [gone]\0");
    assert_eq!((st.ahead, st.behind), (0, 0));
}

#[test]
fn parses_log_records_and_refs() {
    let out = "abc123\x1fabc\x1fAda\x1f1700000000\x1fHEAD -> main, tag: v1, origin/main\x1fFirst: with a \x1f in it\x1e\ndef456\x1fdef\x1fBob\x1f1690000000\x1f\x1fSecond\x1e";
    let log = parse_log(out);
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].refs, vec!["main", "v1", "origin/main"]);
    assert_eq!(log[0].subject, "First: with a \x1f in it");
    assert_eq!(log[1].time, 1690000000);
    assert!(log[1].refs.is_empty());
}

#[test]
fn parses_remotes_once_per_name() {
    let out = "origin\thttps://example.org/a.git (fetch)\norigin\thttps://example.org/a.git (push)\nusb\t/Volumes/USB/thesis.git (fetch)\n";
    let r = parse_remotes(out);
    assert_eq!(r.len(), 2);
    assert_eq!(r[1], Remote { name: "usb".into(), url: "/Volumes/USB/thesis.git".into() });
}

#[test]
fn validates_remote_names_and_urls() {
    assert!(is_valid_remote_name("origin"));
    assert!(is_valid_remote_name("usb-backup"));
    assert!(!is_valid_remote_name("-x"));
    assert!(!is_valid_remote_name("a b"));
    assert!(!is_valid_remote_name("a..b"));
    for ok in ["https://github.com/me/thesis.git", "git@github.com:me/thesis.git", "ssh://host/repo", "/Volumes/USB/t.git", "../backup.git", "C:\\repos\\t.git"] {
        assert!(is_plausible_remote_url(ok), "{ok}");
    }
    for bad in ["", "--upload-pack=x", "not a url", "thesis"] {
        assert!(!is_plausible_remote_url(bad), "{bad}");
    }
}

#[test]
fn relative_times_and_backup_names() {
    assert_eq!(relative_time(1000, 990), "just now");
    assert_eq!(relative_time(1000, 1000 - 60), "1 minute ago");
    assert_eq!(relative_time(10_000, 10_000 - 7200), "2 hours ago");
    assert_eq!(relative_time(1_000_000, 1_000_000 - 3 * 86_400), "3 days ago");
    assert_eq!(relative_time(1_700_000_000, 1_600_000_000), "2020-09-13");
    assert_eq!(backup_branch_name(1_700_000_000), "backup/before-rollback-2023-11-14-221320");
    assert!(check_hash("abc123").is_ok());
    assert!(check_hash("--hard").is_err());
}

#[test]
fn change_letters() {
    let c = FileChange { path: "a".into(), from: None, index: 'M', worktree: 'M' };
    assert!(c.is_staged() && c.is_unstaged());
    assert_eq!((c.letter(true), c.letter(false)), ('M', 'M'));
    assert_eq!(letter_meaning('D'), "Deleted");
}
