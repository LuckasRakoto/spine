use super::*;

const TOOLS: [Command; 3] = [Command::ViewLibrary, Command::ViewWrite, Command::ViewGit];

fn keymap(overrides: &Overrides) -> Keymap {
    Keymap::new(overrides, &TOOLS)
}

#[test]
fn every_default_parses_and_round_trips() {
    for &c in Command::ALL {
        assert!(!c.defaults().is_empty(), "{c:?} has a default");
        for d in c.defaults().iter().filter(|d| **d != PLACE) {
            let b = Binding::parse(d).unwrap_or_else(|| panic!("{d} parses"));
            assert_eq!(Binding::parse(&b.to_config()), Some(b));
            assert!(b.usable(), "{d}");
        }
        assert_eq!(Command::from_id(c.id()), Some(c));
    }
}

#[test]
fn defaults_have_no_conflicts() {
    let km = Keymap::default();
    for &c in Command::ALL {
        for &b in km.get(c) {
            assert!(km.conflicts(c, b).is_empty(), "{c:?} {b:?} conflicts with {:?}", km.conflicts(c, b));
        }
    }
}

#[test]
fn parsing() {
    let b = Binding::parse("ctrl+alt+f5").unwrap();
    assert!(b.ctrl && b.alt && !b.cmd && b.key == Key::F5);
    assert!(b.usable());
    assert_eq!(Binding::parse("Cmd+Shift+g").unwrap().key, Key::G);
    assert_eq!(Binding::parse("Cmd+Enter").unwrap().key, Key::Enter);
    assert!(Binding::parse("Hyper+X").is_none());
    assert!(Binding::parse("Cmd+NotAKey").is_none());
    assert!(!Binding::parse("Shift+A").unwrap().usable(), "Shift+A is typing");
    assert!(Binding::parse("F2").unwrap().usable());
}

#[test]
fn display_text() {
    let p = |s| Binding::parse(s).unwrap();
    assert_eq!(p("Cmd+Shift+G").text_for(true), "Shift+⌘G");
    assert_eq!(p("Cmd+Shift+G").text_for(false), "Ctrl+Shift+G");
    assert_eq!(p("Cmd+Slash").text_for(true), "⌘/");
    assert_eq!(p("Ctrl+Alt+F5").text_for(true), "Ctrl+Option+F5");
    assert_eq!(p("Alt+Up").text_for(false), "Alt+Up");
}

#[test]
fn matching_is_exact() {
    let g = Binding::parse("Cmd+G").unwrap();
    let mac_cmd = Modifiers { mac_cmd: true, command: true, ..Default::default() };
    assert!(g.matches(Key::G, mac_cmd, true));
    assert!(!g.matches(Key::G, Modifiers { shift: true, ..mac_cmd }, true), "Shift+⌘G is not ⌘G");
    assert!(!g.matches(Key::G, Modifiers::CTRL, true), "Control is not ⌘ on a Mac");
    // Windows/Linux: Ctrl is the command key
    let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
    assert!(g.matches(Key::G, ctrl, false));
    assert_eq!(Binding::from_press(Key::G, ctrl, false), g);
    assert_eq!(Binding::from_press(Key::G, mac_cmd, true), g);
}

#[test]
fn overrides_add_remove_reset() {
    let mut o = BTreeMap::new();
    let f6 = Binding::parse("F6").unwrap();
    assert!(edit::add(&mut o, &TOOLS, Command::Compile, f6).is_empty());
    let km = keymap(&o);
    assert_eq!(km.get(Command::Compile).len(), 2);
    assert!(!km.is_default(Command::Compile));
    // Taking ⌘S for Compile removes it from Save.
    let cmd_s = Binding::parse("Cmd+S").unwrap();
    assert_eq!(edit::add(&mut o, &TOOLS, Command::Compile, cmd_s), vec![Command::Save]);
    let km = keymap(&o);
    assert!(km.get(Command::Save).is_empty());
    assert!(km.get(Command::Compile).contains(&cmd_s));
    edit::remove(&mut o, &TOOLS, Command::Compile, f6);
    edit::remove(&mut o, &TOOLS, Command::Compile, cmd_s);
    assert!(keymap(&o).is_default(Command::Compile));
    assert!(!o.contains_key("compile"), "back to default leaves no override");
    edit::reset(&mut o, Command::Save);
    assert!(o.is_empty());
    // An explicitly empty list means "no shortcut", not "default".
    o.insert("quit".into(), vec![]);
    assert!(keymap(&o).get(Command::Quit).is_empty());
    // Junk is ignored.
    o.insert("no-such-command".into(), vec!["Cmd+K".into()]);
    o.insert("find".into(), vec!["Bogus+K".into(), "Cmd+K".into()]);
    let km = keymap(&o);
    assert_eq!(km.get(Command::Find), &[Binding::parse("Cmd+K").unwrap()]);
}

#[test]
fn scopes() {
    // Commit and whiteboard duplicate don't clash with the editor.
    let o = BTreeMap::new();
    let km = keymap(&o);
    let cmd_d = Binding::parse("Cmd+D").unwrap();
    assert!(km.conflicts(Command::ToggleComment, cmd_d).is_empty());
    assert_eq!(km.conflicts(Command::Quit, cmd_d), vec![Command::Duplicate], "global keys clash with everything");
    // Undo/redo are shared by editor and whiteboard, so Duplicate can't take ⌘Z.
    assert_eq!(km.conflicts(Command::Duplicate, Binding::parse("Cmd+Z").unwrap()), vec![Command::Undo]);
}

#[test]
fn fill_placeholders() {
    let ctx = Context::default();
    install(&ctx, &Keymap::default());
    let s = fill(&ctx, "Press {key:save} or {key:nope}.");
    assert!(s.starts_with("Press ") && s.contains("S") && s.ends_with("no shortcut."), "{s}");
    assert_eq!(fill(&ctx, "plain {key:unterminated"), "plain {key:unterminated");
}

#[test]
fn numbers_follow_the_sidebar() {
    let key = |s| Binding::parse(s).unwrap();
    let mut o = BTreeMap::new();
    let km = keymap(&o);
    assert_eq!(km.get(Command::ViewLibrary), &[key("Cmd+1")]);
    assert_eq!(km.get(Command::ViewWrite), &[key("Cmd+2")]);
    assert!(km.get(Command::ViewGrapher).is_empty(), "not in the sidebar: no number");
    assert!(km.is_default(Command::ViewGrapher));

    // An added key stays put, the number still moves.
    edit::add(&mut o, &TOOLS, Command::ViewGit, key("F7"));
    assert_eq!(keymap(&o).get(Command::ViewGit), &[key("Cmd+3"), key("F7")]);
    assert_eq!(Keymap::new(&o, &[Command::ViewGit]).get(Command::ViewGit), &[key("Cmd+1"), key("F7")]);

    // A number given to another command wins over the place, until reset.
    assert_eq!(edit::add(&mut o, &TOOLS, Command::Compile, key("Cmd+2")), vec![Command::ViewWrite]);
    assert!(keymap(&o).get(Command::ViewWrite).is_empty());
    assert_eq!(Keymap::new(&o, &[Command::ViewWrite]).get(Command::ViewWrite), &[key("Cmd+1")]);
    edit::reset(&mut o, Command::Compile);
    assert_eq!(keymap(&o).get(Command::ViewWrite), &[key("Cmd+2")]);

    // Removing the number leaves the tool without one wherever it goes.
    edit::remove(&mut o, &TOOLS, Command::ViewWrite, key("Cmd+2"));
    assert_eq!(o.get("view-write"), Some(&vec![]));
    assert!(Keymap::new(&o, &[Command::ViewWrite]).get(Command::ViewWrite).is_empty());
}
