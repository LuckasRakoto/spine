//! Reordering the sidebar's tools by dragging, and the ⌘+numbers that follow.

use super::*;
use crate::tools::Tool::{self, *};
use egui::{Key, Modifiers, vec2};

type H = Harness<'static, ThesisApp>;

fn view(h: &H) -> View {
    h.state().ws.as_ref().unwrap().view
}

/// Press on `tool`'s icon and move it to `y` pixels from the centre of `to`'s.
fn hold(h: &mut H, tool: Tool, to: Tool, y: f32) -> egui::Pos2 {
    let from = h.get_by_label(tool.name()).rect().center();
    let end = h.get_by_label(to.name()).rect().center() + vec2(0.0, y);
    h.drag_at(from);
    h.run_steps(1);
    for i in 1..=5 {
        h.hover_at(from + (end - from) * (i as f32 / 5.0));
        h.run_steps(1);
    }
    end
}

fn drag(h: &mut H, tool: Tool, to: Tool, y: f32) {
    let end = hold(h, tool, to, y);
    h.drop_at(end);
    h.run_steps(2);
}

/// ⌘1, ⌘2… open these views, in this order.
fn check_numbers(h: &mut H, views: &[View]) {
    for (key, &v) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().zip(views) {
        h.key_press_modifiers(Modifiers::COMMAND, key);
        h.run_steps(2);
        assert_eq!(view(h), v, "{key:?}");
    }
}

#[test]
fn dragging_tools_reorders_them_and_their_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    // Unchanged, the numbers match the icons: the grapher is third.
    check_numbers(&mut h, &[View::Write, View::Library, View::Grapher, View::Git, View::Whiteboard, View::Calendar]);

    // Write goes below the grapher; dragging doesn't open it.
    drag(&mut h, Write, Grapher, 10.0);
    assert_eq!(h.state().config.tools(), [Library, Grapher, Write, Git, Whiteboard, Calendar]);
    assert_eq!(view(&h), View::Calendar, "a drag isn't a click");
    let y = |h: &H, t: Tool| h.get_by_label(t.name()).rect().center().y;
    assert!(y(&h, Library) < y(&h, Grapher) && y(&h, Grapher) < y(&h, Write) && y(&h, Write) < y(&h, Git));
    check_numbers(&mut h, &[View::Library, View::Grapher, View::Write, View::Git, View::Whiteboard, View::Calendar]);

    // To the top and to the bottom, past the other icons.
    drag(&mut h, Whiteboard, Library, -60.0);
    drag(&mut h, Library, Calendar, 90.0);
    let order = [Whiteboard, Grapher, Write, Git, Calendar, Library];
    assert_eq!(h.state().config.tools(), order);
    // Dropped where it was, or cancelled with Esc: nothing moves.
    drag(&mut h, Write, Write, 12.0);
    let end = hold(&mut h, Write, Whiteboard, -10.0);
    h.key_press(Key::Escape);
    h.run_steps(1);
    h.drop_at(end);
    h.run_steps(2);
    assert_eq!(h.state().config.tools(), order);
    // It is saved.
    assert_eq!(crate::config::AppConfig::load(&dir.path().join("config.json")).tools(), order);

    // A hidden tool gives its number to the next one.
    h.state_mut().config.set_tool_shown(Grapher, false);
    h.run_steps(2);
    check_numbers(&mut h, &[View::Whiteboard, View::Write, View::Git, View::Calendar, View::Library]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num6);
    h.run_steps(2);
    assert_eq!(view(&h), View::Library, "there is no sixth icon");

    // Settings > Personalization puts the order back.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Default order").click();
    h.run_steps(2);
    assert_eq!(h.state().config.tools(), Tool::ALL);
    assert!(h.query_by_label("Default order").is_none());
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/sidebar-drag-*.png"]
fn sidebar_drag_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme) in [("dark", crate::theme::ThemeChoice::Dark), ("light", crate::theme::ThemeChoice::Light)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let mut h = harness_with_theme(dir.path(), root, theme);
        h.run_steps(3);
        let end = hold(&mut h, Write, Grapher, 14.0);
        h.render().unwrap().save(out.join(format!("sidebar-drag-{name}.png"))).unwrap();
        h.drop_at(end);
        h.get_by_label("Settings").click();
        h.run_steps(3);
        h.render().unwrap().save(out.join(format!("sidebar-dropped-{name}.png"))).unwrap();
    }
}
