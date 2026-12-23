//! Git against a real repository (skipped when git is missing).

use super::*;
use std::sync::atomic::AtomicBool;

fn repo() -> Option<(tempfile::TempDir, Git)> {
    let bin = find_git()?;
    let dir = tempfile::tempdir().unwrap();
    let root = crate::fsutil::canonicalize(dir.path()).unwrap();
    let g = Git::init(bin, &root).unwrap();
    g.set_identity("Test Writer", "test@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    // Windows runners convert to CRLF on checkout; the tests compare bytes.
    g.run(&["config", "core.autocrlf", "false"]).unwrap();
    Some((dir, g))
}

fn write(g: &Git, rel: &str, text: &str) {
    let p = g.dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

#[test]
fn init_status_stage_commit_and_log() {
    let Some((_d, g)) = repo() else { return };
    assert!(g.dir.join(".gitignore").exists());
    write(&g, "main.tex", "hello\n");
    write(&g, "build/main.aux", "ignored\n");
    let st = g.status().unwrap();
    assert!(st.unborn);
    let paths: Vec<_> = st.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, vec![".gitattributes", ".gitignore", "main.tex"], "build/ is ignored");
    assert_eq!(std::fs::read_to_string(g.dir.join(".gitattributes")).unwrap(), GITATTRIBUTES);

    g.stage(&["main.tex".into()]).unwrap();
    let st = g.status().unwrap();
    assert_eq!(st.staged().count(), 1);
    g.unstage(&["main.tex".into()], true).unwrap();
    assert_eq!(g.status().unwrap().staged().count(), 0);

    assert!(g.commit("   ", true).is_err());
    let short = g.commit("Start the thesis", true).unwrap();
    assert!(!short.is_empty());
    let st = g.status().unwrap();
    assert!(!st.unborn && st.changes.is_empty());
    assert_eq!(st.branch.as_deref(), Some("main"));
    let log = g.log(10).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].subject, "Start the thesis");
    assert_eq!(log[0].author, "Test Writer");
    assert!(g.show(&log[0].hash).unwrap().contains("+hello"));
}

#[test]
fn diff_and_discard() {
    let Some((_d, g)) = repo() else { return };
    write(&g, "a.tex", "one\n");
    g.commit("one", true).unwrap();
    write(&g, "a.tex", "two\n");
    write(&g, "new.tex", "fresh\n");
    let st = g.status().unwrap();
    let a = st.changes.iter().find(|c| c.path == "a.tex").unwrap().clone();
    let n = st.changes.iter().find(|c| c.path == "new.tex").unwrap().clone();
    let d = g.file_diff(&a, false).unwrap();
    assert!(d.contains("-one") && d.contains("+two"));
    assert!(g.file_diff(&n, false).unwrap().contains("+fresh"));
    g.discard(&a).unwrap();
    g.discard(&n).unwrap();
    assert_eq!(std::fs::read_to_string(g.dir.join("a.tex")).unwrap(), "one\n");
    assert!(!g.dir.join("new.tex").exists());
    assert!(g.status().unwrap().changes.is_empty());

    // staged work survives discarding the unstaged edits on top of it
    write(&g, "a.tex", "staged\n");
    g.stage(&["a.tex".into()]).unwrap();
    write(&g, "a.tex", "scribble\n");
    let c = g.status().unwrap().changes[0].clone();
    assert_eq!((c.index, c.worktree), ('M', 'M'));
    g.discard(&c).unwrap();
    assert_eq!(std::fs::read_to_string(g.dir.join("a.tex")).unwrap(), "staged\n");
    assert_eq!(g.status().unwrap().staged().count(), 1);
}

#[test]
fn revert_and_rollback_keep_history_safe() {
    let Some((_d, g)) = repo() else { return };
    write(&g, "a.tex", "v1\n");
    g.commit("v1", true).unwrap();
    write(&g, "a.tex", "v2\n");
    g.commit("v2", true).unwrap();
    write(&g, "a.tex", "v3\n");
    g.commit("v3", true).unwrap();
    let log = g.log(10).unwrap();
    let (v3, v1) = (log[0].hash.clone(), log[2].hash.clone());

    // revert adds a commit undoing v3
    g.revert(&v3).unwrap();
    assert_eq!(std::fs::read_to_string(g.dir.join("a.tex")).unwrap(), "v2\n");
    assert_eq!(g.log(10).unwrap().len(), 4);

    // rollback with uncommitted work: stashed, backup branch made
    write(&g, "a.tex", "unsaved idea\n");
    let r = g.rollback(&v1).unwrap();
    assert!(r.stashed);
    assert!(r.backup.starts_with("backup/before-rollback-"));
    assert_eq!(std::fs::read_to_string(g.dir.join("a.tex")).unwrap(), "v1\n");
    assert_eq!(g.log(10).unwrap().len(), 1);
    // the backup branch still has all four commits
    let backup_log = g.run(&["log", "--oneline", &r.backup]).unwrap();
    assert_eq!(backup_log.lines().count(), 4);
    // and the uncommitted edit is in the stash
    assert!(g.run(&["stash", "list"]).unwrap().contains("before rollback"));
    assert!(g.rollback("--hard").is_err());
}

#[test]
fn repo_folder_names() {
    assert_eq!(repo_folder_name("https://github.com/me/my-thesis.git"), "my-thesis");
    assert_eq!(repo_folder_name("git@github.com:me/thesis.git"), "thesis");
    assert_eq!(repo_folder_name("https://gitlab.com/group/sub/phd/"), "phd");
    assert_eq!(repo_folder_name("/Volumes/USB/backup.git"), "backup");
    assert_eq!(repo_folder_name(r"C:\Users\me\thesis.git"), "thesis");
    assert_eq!(repo_folder_name("git@host:repo"), "repo");
    assert_eq!(repo_folder_name("https://x.org/?q=1"), "project");
    assert_eq!(repo_folder_name(""), "project");
}

#[test]
fn clone_errors_say_what_to_do() {
    assert!(explain_clone_error("fatal: could not read Username for 'https://github.com': terminal prompts disabled").contains("SSH address"));
    assert!(explain_clone_error("Host key verification failed.\nfatal: Could not read from remote repository.").contains("trusted"));
    assert!(explain_clone_error("remote: Repository not found.\nfatal: repository 'https://github.com/x/y.git/' not found").starts_with("No repository"));
    assert!(explain_clone_error("fatal: unable to access 'https://nope.invalid/': Could not resolve host: nope.invalid").contains("reach"));
    assert_eq!(explain_clone_error("fatal: something else"), "something else");
}

#[test]
fn clone_a_repository_and_clean_up_after_a_failure() {
    let Some((_d, g)) = repo() else { return };
    write(&g, "main.tex", "\\documentclass{article}\n");
    g.commit("first", true).unwrap();
    let out = tempfile::tempdir().unwrap();
    let out = crate::fsutil::canonicalize(out.path()).unwrap();
    let no = AtomicBool::new(false);

    let dest = out.join("copy");
    Git::clone_repo(&g.bin, &g.dir.to_string_lossy(), &dest, &no).unwrap();
    // (git may check out CRLF line endings on Windows: core.autocrlf.)
    assert_eq!(std::fs::read_to_string(dest.join("main.tex")).unwrap().replace('\r', ""), "\\documentclass{article}\n");
    assert!(Git::open(g.bin.clone(), &dest).is_some(), "a repository, with its history");

    // A bad address: an error, and no half-made folder left behind.
    let missing = out.join("missing");
    let e = Git::clone_repo(&g.bin, &out.join("nothing-here").to_string_lossy(), &missing, &no).unwrap_err();
    assert!(e.starts_with("No repository"), "{e}");
    assert!(!missing.exists());
    // Cancelled: the same.
    let cancelled = out.join("cancelled");
    let yes = AtomicBool::new(true);
    assert_eq!(Git::clone_repo(&g.bin, &g.dir.to_string_lossy(), &cancelled, &yes).unwrap_err(), "Cancelled.");
    assert!(!cancelled.exists());
    // A folder that was already there (empty) is kept on failure.
    let kept = out.join("kept");
    std::fs::create_dir(&kept).unwrap();
    assert!(Git::clone_repo(&g.bin, &out.join("nothing-here").to_string_lossy(), &kept, &no).is_err());
    assert!(kept.is_dir());
}

#[test]
fn remotes_push_and_pull_to_a_local_bare_repository() {
    let Some((_d, g)) = repo() else { return };
    let bare_dir = tempfile::tempdir().unwrap();
    let bare = crate::fsutil::canonicalize(bare_dir.path()).unwrap().join("backup.git");
    g.run(&["init", "-q", "--bare", bare.to_str().unwrap()]).unwrap();

    assert!(g.add_remote("bad name", "x").is_err());
    assert!(g.add_remote("usb", "--upload-pack=evil").is_err());
    g.add_remote("usb", bare.to_str().unwrap()).unwrap();
    assert_eq!(g.remotes().unwrap()[0].name, "usb");

    write(&g, "a.tex", "v1\n");
    g.commit("v1", true).unwrap();
    let st = g.status().unwrap();
    assert!(st.upstream.is_none());
    g.push("usb", &st).unwrap();
    let st = g.status().unwrap();
    assert_eq!(st.upstream.as_deref(), Some("usb/main"));
    assert_eq!(st.ahead, 0);

    write(&g, "a.tex", "v2\n");
    g.commit("v2", true).unwrap();
    assert_eq!(g.status().unwrap().ahead, 1);
    g.push("usb", &g.status().unwrap()).unwrap();
    g.fetch().unwrap();
    assert_eq!(g.pull(None).unwrap(), "Already up to date");
    assert_eq!(g.status().unwrap().ahead, 0);

    g.remove_remote("usb").unwrap();
    assert!(g.remotes().unwrap().is_empty());
}

/// The app binary next to the test binary, to act as the merge driver;
/// None when it isn't built, or is older than the merge code (an old
/// Spine would open a window instead of merging).
fn spine_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = if cfg!(windows) { "spine.exe" } else { "spine" };
    let bin = exe.ancestors().skip(1).take(3).map(|d| d.join(name)).find(|p| p.is_file())?;
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/json_merge.rs");
    (modified(&bin)? >= modified(&source)?).then_some(bin)
}

/// A remote, a clone `a` with one commit pushed and a clone `b` of it.
fn two_clones() -> Option<(tempfile::TempDir, Git, Git)> {
    let bin = find_git()?;
    let dir = tempfile::tempdir().unwrap();
    let base = crate::fsutil::canonicalize(dir.path()).unwrap();
    let remote = base.join("remote.git");
    let setup = |g: &Git| {
        g.set_identity("Test Writer", "test@example.invalid").unwrap();
        g.run(&["config", "commit.gpgsign", "false"]).unwrap();
        g.run(&["config", "core.autocrlf", "false"]).unwrap();
    };
    Git::new(bin.clone(), base.clone()).run(&["init", "-q", "--bare", "-b", "main", remote.to_str().unwrap()]).unwrap();
    std::fs::create_dir(base.join("a")).unwrap();
    let a = Git::init(bin.clone(), &base.join("a")).unwrap();
    setup(&a);
    a.add_remote("origin", remote.to_str().unwrap()).unwrap();
    write(&a, "ch.tex", "line1\nline2\nline3\nline4\nline5\n");
    write(&a, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"\"}\n  ],\n  \"next_id\": 2\n}\n");
    a.commit("base", true).unwrap();
    a.push("origin", &a.status().unwrap()).unwrap();
    let no = AtomicBool::new(false);
    Git::clone_repo(&bin, remote.to_str().unwrap(), &base.join("b"), &no).unwrap();
    let b = Git::open(bin, &base.join("b")).unwrap();
    setup(&b);
    Some((dir, a, b))
}

fn read(g: &Git, rel: &str) -> String {
    std::fs::read_to_string(g.dir.join(rel)).unwrap().replace('\r', "")
}

fn library(g: &Git) -> serde_json::Value {
    serde_json::from_str(&read(g, ".spine/library.json")).unwrap()
}

#[test]
fn pull_keeps_uncommitted_work_and_merges_spine_files() {
    let Some(spine) = spine_binary() else { return };
    let Some((_d, a, b)) = two_clones() else { return };
    // There: notes on paper 1 and line 1, pushed.
    write(&a, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"from a\"}\n  ],\n  \"next_id\": 2\n}\n");
    write(&a, "ch.tex", "line1 a\nline2\nline3\nline4\nline5\n");
    a.commit("a", true).unwrap();
    a.push("origin", &a.status().unwrap()).unwrap();
    // Here, not committed: a new paper and line 5. A plain pull refuses.
    write(&b, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"\"},\n    {\"id\": 2, \"notes\": \"from b\"}\n  ],\n  \"next_id\": 3\n}\n");
    write(&b, "ch.tex", "line1\nline2\nline3\nline4\nline5 b\n");
    assert!(b.run(&["pull", "-q", "--ff-only"]).unwrap_err().contains("would be overwritten"));

    let msg = b.pull(Some(&spine)).unwrap();
    assert!(msg.starts_with("Pulled 1 new commit") && msg.contains("kept"), "{msg}");
    assert_eq!(read(&b, "ch.tex"), "line1 a\nline2\nline3\nline4\nline5 b\n", "both edits");
    assert_eq!(library(&b), serde_json::json!({"papers": [{"id": 1, "notes": "from a"}, {"id": 2, "notes": "from b"}], "next_id": 3}));
    let st = b.status().unwrap();
    assert_eq!(st.behind, 0);
    assert!(st.changes.iter().all(|c| !c.is_conflicted()) && st.changes.len() == 2, "still uncommitted: {:?}", st.changes);
    assert!(b.run(&["stash", "list"]).unwrap().trim().is_empty(), "nothing left aside");
}

#[test]
fn pull_combines_commits_on_both_sides() {
    let Some(spine) = spine_binary() else { return };
    let Some((_d, a, b)) = two_clones() else { return };
    // Both add a paper (the same id) and edit different lines, and commit.
    write(&a, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"\"},\n    {\"id\": 2, \"notes\": \"a's\"}\n  ],\n  \"next_id\": 3\n}\n");
    write(&a, "ch.tex", "line1 a\nline2\nline3\nline4\nline5\n");
    a.commit("a", true).unwrap();
    a.push("origin", &a.status().unwrap()).unwrap();
    write(&b, ".spine/library.json", "{\n  \"papers\": [\n    {\"id\": 1, \"notes\": \"\"},\n    {\"id\": 2, \"notes\": \"b's\"}\n  ],\n  \"next_id\": 3\n}\n");
    write(&b, "ch.tex", "line1\nline2\nline3\nline4\nline5 b\n");
    b.commit("b", true).unwrap();

    let msg = b.pull(Some(&spine)).unwrap();
    assert!(msg.contains("combined"), "{msg}");
    assert_eq!(read(&b, "ch.tex"), "line1 a\nline2\nline3\nline4\nline5 b\n");
    let lib = library(&b);
    let notes: Vec<&str> = lib["papers"].as_array().unwrap().iter().map(|p| p["notes"].as_str().unwrap()).collect();
    assert_eq!(notes, ["", "a's", "b's"], "both new papers, each with its own id: {lib}");
    assert_eq!(lib["next_id"], 4);
    let st = b.status().unwrap();
    assert!(st.changes.is_empty() && st.ahead == 2 && st.behind == 0, "a merge commit to push: {st:?}");
}

#[test]
fn pull_marks_lines_changed_on_both_sides() {
    let Some(spine) = spine_binary() else { return };
    let Some((_d, a, b)) = two_clones() else { return };
    write(&a, "ch.tex", "line1\nline2 a\nline3\nline4\nline5\n");
    a.commit("a", true).unwrap();
    a.push("origin", &a.status().unwrap()).unwrap();
    // Not committed here: the same line.
    write(&b, "ch.tex", "line1\nline2 b\nline3\nline4\nline5\n");
    let e = b.pull(Some(&spine)).unwrap_err();
    assert!(e.contains("ch.tex") && e.contains("<<<<<<<"), "{e}");
    let text = read(&b, "ch.tex");
    assert!(text.contains("<<<<<<<") && text.contains("line2 a") && text.contains("line2 b"), "{text}");
    let st = b.status().unwrap();
    assert_eq!(st.behind, 0, "pulled");
    assert!(st.changes.iter().all(|c| !c.is_conflicted()), "an ordinary change now: {:?}", st.changes);
    assert!(b.run(&["stash", "list"]).unwrap().trim().is_empty(), "the markers hold both versions");

    // Committed on both sides: a merge waits for the fix and a commit.
    write(&b, "ch.tex", "line1\nline2 b\nline3\nline4\nline5\n");
    b.commit("b", true).unwrap();
    write(&a, "ch.tex", "line1\nline2 a2\nline3\nline4\nline5\n");
    a.run(&["pull", "-q"]).ok();
    a.commit("a2", true).unwrap();
    a.push("origin", &a.status().unwrap()).unwrap();
    let e = b.pull(Some(&spine)).unwrap_err();
    assert!(e.contains("ch.tex"), "{e}");
    write(&b, "ch.tex", "line1\nline2 both\nline3\nline4\nline5\n");
    b.commit("Combine", true).unwrap();
    let st = b.status().unwrap();
    assert!(st.changes.is_empty() && st.behind == 0, "{st:?}");
}

#[test]
fn merge_driver_is_registered_once() {
    let Some((_d, g)) = repo() else { return };
    let exe = Path::new(r"C:\Program Files\Spine\spine.exe");
    g.install_merge_driver(exe).unwrap();
    g.install_merge_driver(exe).unwrap();
    let attrs = read(&g, ".git/info/attributes");
    assert_eq!(attrs.matches("merge=spine-json").count(), 1, "{attrs}");
    let driver = g.run(&["config", "--get", "merge.spine-json.driver"]).unwrap();
    assert_eq!(driver.trim(), "\"C:/Program Files/Spine/spine.exe\" merge-json %O %A %B");
    let check = g.run(&["check-attr", "merge", "--", ".spine/library.json", "sub/.spine/settings.json", "main.tex"]).unwrap();
    assert!(check.contains(".spine/library.json: merge: spine-json") && check.contains("sub/.spine/settings.json: merge: spine-json"), "{check}");
    assert!(check.contains("main.tex: merge: unspecified"), "{check}");
}

#[test]
fn open_finds_the_repository_root_from_a_subfolder() {
    let Some((_d, g)) = repo() else { return };
    write(&g, "chapters/x.tex", "x");
    let sub = g.dir.join("chapters");
    let found = Git::open(g.bin.clone(), &sub).unwrap();
    assert_eq!(found.dir, g.dir);
    let not_repo = tempfile::tempdir().unwrap();
    assert!(Git::open(g.bin.clone(), not_repo.path()).is_none());
}

#[test]
fn line_ending_only_changes_are_hidden() {
    let Some((_d, g)) = repo() else { return };
    write(&g, "a.tex", "one\ntwo\n");
    write(&g, "b.tex", "one\ntwo\n");
    g.commit("Start", true).unwrap();
    assert!(g.status().unwrap().changes.is_empty());
    // As a Windows checkout or editor would write them.
    write(&g, "a.tex", "one\r\ntwo\r\n");
    write(&g, "b.tex", "one\r\nthree\r\n");
    let st = g.status().unwrap();
    let paths: Vec<_> = st.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, vec!["b.tex"], "a.tex only changed its line endings");
    // Staged changes and new files are never hidden.
    write(&g, "c.tex", "new\r\n");
    g.stage(&["a.tex".into()]).unwrap();
    let st = g.status().unwrap();
    let paths: Vec<_> = st.changes.iter().map(|c| c.path.as_str()).collect();
    assert!(paths.contains(&"b.tex") && paths.contains(&"c.tex"));
}

#[test]
fn library_pdfs_are_tracked_even_when_pdfs_are_ignored() {
    let Some((_d, g)) = repo() else { return };
    let untracked = |g: &Git| -> Vec<String> { g.status().unwrap().changes.iter().map(|c| c.path.clone()).collect() };
    // Nothing ignores the papers: the .gitignore is left alone.
    write(&g, ".gitignore", "build/\n");
    write(&g, "papers/smith2020.pdf", "%PDF");
    assert!(!g.ensure_tracked(&g.dir.join("papers")).unwrap());
    assert_eq!(read(&g, ".gitignore"), "build/\n");
    // A LaTeX .gitignore that drops every PDF, without a final newline.
    write(&g, ".gitignore", "build/\n*.pdf");
    write(&g, "main.pdf", "%PDF");
    assert!(!untracked(&g).contains(&"papers/smith2020.pdf".to_string()));
    assert!(g.ensure_tracked(&g.dir.join("papers")).unwrap());
    let paths = untracked(&g);
    assert!(paths.contains(&"papers/smith2020.pdf".to_string()), "{paths:?}");
    assert!(!paths.contains(&"main.pdf".to_string()), "the compiled thesis stays ignored: {paths:?}");
    assert!(read(&g, ".gitignore").starts_with("build/\n*.pdf\n\n# Spine"));
    assert!(!g.ensure_tracked(&g.dir.join("papers")).unwrap(), "only once");
    // An ignored folder, deeper down.
    write(&g, ".gitignore", "refs/\n");
    write(&g, "refs/papers/a.pdf", "%PDF");
    write(&g, "refs/other.txt", "x");
    assert!(g.ensure_tracked(&g.dir.join("refs/papers")).unwrap());
    let paths = untracked(&g);
    assert!(paths.contains(&"refs/papers/a.pdf".to_string()), "{paths:?}");
    assert!(!g.ensure_tracked(&std::env::temp_dir()).unwrap(), "outside the repository");
}

#[test]
fn whiteboards_are_tracked_even_when_ignored() {
    let Some((_d, g)) = repo() else { return };
    let paths = |g: &Git| -> Vec<String> { g.status().unwrap().changes.iter().map(|c| c.path.clone()).collect() };
    let listed = |g: &Git, p: &str| paths(g).iter().any(|c| c == p);
    let boards = g.dir.join(".spine/whiteboards.json");
    write(&g, ".gitignore", ".spine/\n");
    write(&g, ".spine/chats.json", "{}");
    assert!(!g.ensure_file_tracked(&boards).unwrap(), "no boards yet: nothing to track");
    write(&g, ".spine/whiteboards.json", "{}");
    // Nothing ignores them: the .gitignore is left alone.
    write(&g, ".gitignore", "build/\n");
    assert!(!g.ensure_file_tracked(&boards).unwrap());
    assert_eq!(read(&g, ".gitignore"), "build/\n");
    // The whole folder ignored: only the whiteboards come back.
    for ignore in [".spine/", ".spine", ".*", "*"] {
        write(&g, ".gitignore", ignore);
        assert!(g.ensure_file_tracked(&boards).unwrap(), "{ignore}");
        assert!(listed(&g, ".spine/whiteboards.json"), "{ignore}: {:?}", paths(&g));
        assert!(!listed(&g, ".spine/chats.json"), "{ignore}: {:?}", paths(&g));
        assert!(!g.ensure_file_tracked(&boards).unwrap(), "only once");
        // Another of Spine's files joins them.
        write(&g, ".spine/dictionary.json", "{}");
        assert!(g.ensure_file_tracked(&g.dir.join(".spine/dictionary.json")).unwrap(), "{ignore}");
        assert!(listed(&g, ".spine/dictionary.json") && listed(&g, ".spine/whiteboards.json"), "{ignore}: {:?}", paths(&g));
        assert!(!listed(&g, ".spine/chats.json"), "{ignore}: {:?}", paths(&g));
    }
    // Only the file ignored: the rest of the folder stays as it was.
    write(&g, ".gitignore", "whiteboards.json\n");
    assert!(g.ensure_file_tracked(&boards).unwrap());
    assert!(listed(&g, ".spine/whiteboards.json") && listed(&g, ".spine/chats.json"));
    // A .gitignore inside the folder wins over the repository's: no lines
    // that don't help are left behind.
    write(&g, ".gitignore", "build/\n");
    write(&g, ".spine/.gitignore", "*\n");
    assert!(!g.ensure_file_tracked(&boards).unwrap());
    assert_eq!(read(&g, ".gitignore"), "build/\n");
    // A project ignored as a whole is left alone; one that isn't works in a
    // folder of the repository too.
    let sub = g.dir.join("thesis/.spine/whiteboards.json");
    write(&g, "thesis/.spine/whiteboards.json", "{}");
    write(&g, ".gitignore", "thesis/\n");
    assert!(!g.ensure_file_tracked(&sub).unwrap());
    write(&g, ".gitignore", ".spine/\n");
    assert!(g.ensure_file_tracked(&sub).unwrap());
    assert!(listed(&g, "thesis/.spine/whiteboards.json"));
}

#[test]
fn gitattributes_is_written_only_when_missing() {
    let Some((_d, g)) = repo() else { return };
    write(&g, ".gitattributes", "*.tex text\n");
    g.ensure_gitattributes().unwrap();
    assert_eq!(read(&g, ".gitattributes"), "*.tex text\n");
    std::fs::remove_file(g.dir.join(".gitattributes")).unwrap();
    g.ensure_gitattributes().unwrap();
    assert_eq!(read(&g, ".gitattributes"), GITATTRIBUTES);
}

#[test]
fn numstat_paths() {
    let got = parse_numstat_paths("1\t2\ta.tex\0-\t-\tfig.png\x000\t0\tdir/run.sh\0");
    assert_eq!(got.len(), 3);
    assert!(got.contains("a.tex") && got.contains("fig.png") && got.contains("dir/run.sh"));
}
