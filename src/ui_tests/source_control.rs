//! Source control end to end: committing, the diff, rolling back and cloning
//! a thesis from git.

use super::*;

/// Source control: initialise, commit, see a diff, push to a local
/// "USB" remote and roll back, all through the UI.
#[test]
fn git_ui_flow() {
    if crate::git::find_git().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    fn ws<'a>(h: &'a Harness<'static, ThesisApp>) -> &'a crate::app::WsState {
        h.state().ws.as_ref().unwrap()
    }
    let wait = |h: &mut Harness<'static, ThesisApp>, what: &str, f: &dyn Fn(&crate::app::WsState) -> bool| {
        if !step_until(h, Duration::from_secs(20), |a| a.ws.as_ref().is_some_and(f)) {
            let w = ws(h);
            panic!(
                "timed out waiting for {what}: busy {:?}, last error {:?}, remotes {:?}, new remote {:?} {:?}",
                w.git.busy,
                w.git.last_error,
                w.git.remotes.iter().map(|r| &r.name).collect::<Vec<_>>(),
                w.git_ui.new_remote_name,
                w.git_ui.new_remote_url,
            );
        }
    };

    h.get_by_label("Source control").click();
    h.run_steps(2);
    assert_eq!(ws(&h).view, View::Git);
    h.get_by_label("Initialize repository").click();
    wait(&mut h, "repository", &|w| w.git.repo.is_some() && w.git.status.is_some());
    let repo = ws(&h).git.repo.clone().unwrap();
    repo.set_identity("UI Test", "ui@example.invalid").unwrap();
    repo.run(&["config", "commit.gpgsign", "false"]).unwrap();
    repo.run(&["config", "core.autocrlf", "false"]).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().ws.as_mut().unwrap().git.refresh(&ctx);
    wait(&mut h, "changes", &|w| w.git.change_count() > 3 && w.git.identity.0.is_some());

    // First commit: message + "Commit all".
    h.get_by_label("Commit message").click();
    h.get_by_label("Commit message").type_text("Start the thesis");
    h.run_steps(2);
    h.get_by_label("Commit all").click();
    wait(&mut h, "first commit", &|w| w.git.log.len() == 1 && w.git.change_count() == 0);
    assert_eq!(ws(&h).git.log[0].subject, "Start the thesis");
    assert!(ws(&h).git_ui.message.is_empty());

    // Edit a chapter on disk: it shows up, and clicking it shows the diff.
    let intro = root.join("chapters/introduction.tex");
    let original = std::fs::read_to_string(&intro).unwrap();
    std::fs::write(&intro, format!("{original}A brand new sentence.\n")).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().ws.as_mut().unwrap().git.refresh(&ctx);
    wait(&mut h, "modified file", &|w| w.git.change_count() == 1);
    h.get_by_label("chapters/introduction.tex").click();
    wait(&mut h, "diff", &|w| w.git_ui.diff.as_ref().is_some_and(|(_, d)| d.as_ref().is_ok_and(|d| d.contains("+A brand new sentence."))));

    h.get_by_label("Commit message").click();
    h.get_by_label("Commit message").type_text("Add a sentence");
    h.run_steps(2);
    h.get_by_label("Commit all").click();
    wait(&mut h, "second commit", &|w| w.git.log.len() == 2);

    // Add a local bare repository as a remote and push to it.
    let bare = crate::fsutil::canonicalize(dir.path()).unwrap().join("usb-backup.git");
    repo.run(&["init", "-q", "--bare", bare.to_str().unwrap()]).unwrap();
    h.state_mut().ws.as_mut().unwrap().git_ui.new_remote_url = bare.display().to_string();
    h.run_steps(2);
    h.get_by_label("Add").click();
    wait(&mut h, "remote", &|w| w.git.remotes.len() == 1);
    assert_eq!(ws(&h).git.remotes[0].name, "origin");
    h.get_by_label("Push").click();
    wait(&mut h, "push", &|w| w.git.status.as_ref().is_some_and(|s| s.upstream.is_some() && s.ahead == 0));

    // Roll back to the first commit through the confirmation dialog.
    let first = ws(&h).git.log[1].clone();
    h.state_mut().ws.as_mut().unwrap().git_ui.confirm = Some(crate::git_view::GitConfirm::Rollback { hash: first.hash, subject: first.subject });
    h.run_steps(2);
    h.get_by_label("Roll back").click();
    wait(&mut h, "rollback", &|w| w.git.log.len() == 1 && w.git.busy.is_empty());
    assert_eq!(std::fs::read_to_string(&intro).unwrap(), original);
    let branches = repo.run(&["branch", "--list", "backup/*"]).unwrap();
    assert!(branches.contains("backup/before-rollback-"), "backup branch kept: {branches}");
}

/// Rolling back with git restores the whiteboards too, instead of the
/// boards in memory overwriting the restored file.
#[test]
fn git_rollback_restores_whiteboards() {
    let Some(bin) = crate::git::find_git() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    let g = crate::git::Git::init(bin, &root).unwrap();
    g.set_identity("T", "t@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    g.run(&["config", "core.autocrlf", "false"]).unwrap();
    // Commit with no boards, then create one and commit again.
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.save_library_now();
    }
    g.commit("no boards", true).unwrap();
    let first = g.log(1).unwrap()[0].hash.clone();
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.boards.boards.push(crate::whiteboard::Board::new(1, "Chapter plan"));
        w.boards_changed();
        w.save_library_now();
        assert!(w.ws.meta_dir().join("whiteboards.json").is_file());
    }
    g.commit("add a board", true).unwrap();
    let ctx = h.ctx.clone();
    let w = h.state_mut().ws.as_mut().unwrap();
    w.git = crate::git::GitState::new(&root);
    w.git.run_op(&ctx, "Roll back", move |g| g.rollback(&first).map(|_| String::new()));
    assert!(step_until(&mut h, Duration::from_secs(20), |a| a.ws.as_ref().is_some_and(|w| w.git.busy.is_empty() && w.boards.boards.is_empty())));
    // and saving again keeps the restored (empty) state on disk
    h.state_mut().ws.as_mut().unwrap().save_library_now();
    let w = h.state().ws.as_ref().unwrap();
    let (boards, _) = crate::app::WsState::load_boards(&w.ws, &w.board_places);
    assert!(boards.boards.is_empty());
}

#[test]
fn source_control_diff_opens_with_the_mouse() {
    let Some(bin) = crate::git::find_git() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let g = crate::git::Git::init(bin, &root).unwrap();
    g.set_identity("A. Student", "student@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    g.commit("Set up the thesis", true).unwrap();
    std::fs::write(root.join("chapters/results.tex"), "\\chapter{Results}\nAccuracy improves by 3 points.\n").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.get_by_label("Source control").click();
    step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.git.change_count() == 1));
    h.run_steps(3);

    let row = h.get_by_label("chapters/results.tex").rect();
    mouse_click(&mut h, row.left_center() + egui::vec2(40.0, 0.0));
    assert_eq!(
        h.state().ws.as_ref().unwrap().git_ui.selection,
        Some(crate::git_view::GitSelection::File { path: "chapters/results.tex".into(), staged: false }),
        "clicking a changed file selects it"
    );
    let has_diff = |a: &ThesisApp| a.ws.as_ref().is_some_and(|w| w.git_ui.diff.as_ref().is_some_and(|(_, d)| d.as_ref().is_ok_and(|d| d.contains("+Accuracy improves"))));
    assert!(step_until(&mut h, Duration::from_secs(5), has_diff), "and loads its diff: {:?}", h.state().ws.as_ref().unwrap().git_ui.diff);

    let commit = h.get_by_label("Set up the thesis").rect();
    mouse_click(&mut h, commit.center());
    assert!(matches!(h.state().ws.as_ref().unwrap().git_ui.selection, Some(crate::git_view::GitSelection::Commit { .. })), "clicking a commit selects it");
}

#[test]
fn source_control_panel_keeps_room_for_the_diff() {
    let Some(bin) = crate::git::find_git() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let g = crate::git::Git::init(bin, &root).unwrap();
    g.set_identity("A. Student", "student@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    g.commit("Set up the thesis", true).unwrap();
    g.add_remote("origin", "https://codeberg.org/someone/a-rather-long-repository-name-for-a-thesis.git").unwrap();
    std::fs::write(root.join("chapters/results.tex"), "\\chapter{Results}\nAccuracy improves by 3 points.\n").unwrap();
    // A larger interface, as on a Windows laptop at 150 %.
    let config = crate::config::AppConfig { theme: crate::theme::ThemeChoice::Light, tour_seen: true, ui_zoom: 1.3, ..Default::default() };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    h.get_by_label("Source control").click();
    step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.git.change_count() == 1 && !w.git.remotes.is_empty()));
    h.run_steps(200);
    let hint = h.get_by_label("Select a changed file or a commit to see what changed.").rect();
    assert!(hint.width() > 300.0, "the diff area keeps its room: {hint:?}");
    // The panel stays at its usual width (340 + the sidebar), not merely
    // under the 60 % cap: nothing in it asks for more room than it has.
    assert!(hint.left() < 56.0 + 340.0 + 30.0, "the panel didn't grow: diff area starts at {}", hint.left());
}

#[test]
fn new_thesis_can_be_cloned_from_git() {
    let Some(bin) = crate::git::find_git() else { return };
    let dir = tempfile::tempdir().unwrap();
    let base = crate::fsutil::canonicalize(dir.path()).unwrap();
    // A thesis in a repository somewhere else (a local path stands in for a server).
    let source = base.join("src/phd-thesis");
    std::fs::create_dir_all(&source).unwrap();
    let g = crate::git::Git::init(bin, &source).unwrap();
    g.set_identity("Test Writer", "test@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    std::fs::write(source.join("main.tex"), "\\documentclass{report}\n\\begin{document}\nCloned\n\\end{document}\n").unwrap();
    g.commit("first", true).unwrap();
    let parent = base.join("theses");
    std::fs::create_dir(&parent).unwrap();

    let cfg = dir.path().join("config.json");
    crate::config::AppConfig { theme: crate::theme::ThemeChoice::Dark, tour_seen: true, ..Default::default() }.save(&cfg).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| ThesisApp::with_config(cc, cfg, None));
    h.run_steps(2);
    h.get_by_label("New project…").click();
    h.run_steps(2);
    h.state_mut().new_dialog.as_mut().unwrap().parent = parent.clone();
    // Let the modal stop re-centring before clicking in it.
    h.run_steps(3);
    h.get_by_label("Clone from git").click();
    h.run_steps(3);
    assert_eq!(h.state().new_dialog.as_ref().unwrap().mode, crate::new_thesis::Mode::Clone);
    h.get_by_label("Repository address").click();
    h.get_by_label("Repository address").type_text(&source.to_string_lossy());
    h.run_steps(2);
    assert_eq!(h.state().new_dialog.as_ref().unwrap().clone_name, "phd-thesis", "folder name follows the address");
    h.get_by_label("Clone").click();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while h.state().ws.is_none() {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for the clone");
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.run_steps(1);
    }
    let root = parent.join("phd-thesis");
    assert!(h.state().new_dialog.is_none());
    assert_eq!(h.state().ws.as_ref().unwrap().ws.root, root);
    assert!(std::fs::read_to_string(root.join("main.tex")).unwrap().contains("Cloned"));
    assert!(root.join(".git").exists(), "a repository, ready to push and pull");
}
