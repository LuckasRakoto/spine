//! Rebindable keyboard shortcuts.
//!
//! Every app command has default bindings here; the user's changes are
//! stored in the config as overrides (`command id → ["Cmd+Shift+G", …]`), so
//! new defaults in later versions still reach anyone who hasn't changed
//! that command. The active keymap lives in egui's context data, so any
//! view can ask `keymap::pressed(ctx, Command::Save)` or show the
//! binding with `keymap::label(ctx, Command::Save)`.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{Context, Event, Id, InputState, Key, Modifiers};

/// Where a command applies. Two commands may share a key only if their
/// scopes never overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Anywhere in the app.
    Global,
    /// Anywhere a thesis is open.
    Thesis,
    /// The text editor.
    Editor,
    /// Both the editor and the whiteboard (undo, redo).
    EditorAndWhiteboard,
    /// The commit message box.
    Commit,
    /// The whiteboard canvas.
    Whiteboard,
}

impl Scope {
    fn overlaps(self, other: Scope) -> bool {
        use Scope::*;
        match (self, other) {
            (Global, _) | (_, Global) => true,
            (Thesis, _) | (_, Thesis) => true,
            (EditorAndWhiteboard, Editor | Whiteboard | EditorAndWhiteboard) | (Editor | Whiteboard, EditorAndWhiteboard) => true,
            // The commit box handles ⌘Enter before the app does, so it may share keys with editor commands; likewise the whiteboard.
            (a, b) => a == b,
        }
    }
}

macro_rules! commands {
    ($( $v:ident => $id:literal, $label:literal, $group:literal, $scope:ident, [$($def:literal),*] ;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Command { $($v),* }

        impl Command {
            pub const ALL: &'static [Command] = &[$(Command::$v),*];
            /// Stable name used in the config file.
            pub fn id(self) -> &'static str { match self { $(Command::$v => $id),* } }
            pub fn label(self) -> &'static str { match self { $(Command::$v => $label),* } }
            pub fn group(self) -> &'static str { match self { $(Command::$v => $group),* } }
            pub fn scope(self) -> Scope { match self { $(Command::$v => Scope::$scope),* } }
            pub fn defaults(self) -> &'static [&'static str] { match self { $(Command::$v => &[$($def),*]),* } }
            pub fn from_id(id: &str) -> Option<Command> { match id { $($id => Some(Command::$v),)* _ => None } }
        }
    };
}

commands! {
    Save => "save", "Save all (and compile, if enabled)", "Editing", Thesis, ["Cmd+S"];
    Compile => "compile", "Compile", "Editing", Thesis, ["Cmd+Enter"];
    Undo => "undo", "Undo", "Editing", EditorAndWhiteboard, ["Cmd+Z"];
    Redo => "redo", "Redo", "Editing", EditorAndWhiteboard, ["Cmd+Shift+Z", "Cmd+Y"];
    ToggleComment => "toggle-comment", "Toggle comment", "Editing", Editor, ["Cmd+Slash"];
    Bold => "bold", "Bold (\\textbf)", "Formatting", Editor, ["Cmd+B"];
    Italic => "italic", "Italic (\\textit)", "Formatting", Editor, ["Cmd+I"];
    Underline => "underline", "Underline (\\underline)", "Formatting", Editor, ["Cmd+U"];
    Emphasis => "emphasis", "Emphasis (\\emph)", "Formatting", Editor, ["Cmd+E"];
    Monospace => "monospace", "Monospace (\\texttt)", "Formatting", Editor, ["Cmd+Shift+M"];
    Find => "find", "Find and replace", "Editing", Thesis, ["Cmd+F"];
    FindNext => "find-next", "Find next", "Editing", Thesis, ["Cmd+G"];
    FindPrevious => "find-previous", "Find previous", "Editing", Thesis, ["Cmd+Shift+G"];
    InsertCitation => "insert-citation", "Insert citation", "Editing", Thesis, ["Cmd+Shift+C"];
    ShowInPdf => "show-in-pdf", "Show cursor position in PDF", "Editing", Thesis, ["Cmd+J"];
    ToggleAssistant => "toggle-assistant", "Show or hide the chatbot", "Editing", Thesis, ["Cmd+Shift+A"];
    AddToAssistant => "add-to-assistant", "Add the selection to the chatbot", "Editing", Thesis, ["Cmd+L"];
    CloseTab => "close-tab", "Close tab", "Editing", Thesis, ["Cmd+W"];
    ViewWrite => "view-write", "Go to Write", "Navigation", Thesis, ["Cmd+1"];
    ViewLibrary => "view-library", "Go to Library", "Navigation", Thesis, ["Cmd+2"];
    ViewGit => "view-git", "Go to Source control", "Navigation", Thesis, ["Cmd+3"];
    ViewWhiteboard => "view-whiteboard", "Go to Whiteboard", "Navigation", Thesis, ["Cmd+4"];
    ViewGrapher => "view-grapher", "Go to Function grapher", "Navigation", Thesis, ["Cmd+5"];
    NewThesis => "new-thesis", "New project", "Project", Global, ["Cmd+N"];
    OpenThesis => "open-thesis", "Open project", "Project", Global, ["Cmd+O"];
    AddPaper => "add-paper", "Add paper", "Project", Thesis, ["Cmd+Shift+N"];
    Quit => "quit", "Quit", "Project", Global, ["Cmd+Q"];
    Commit => "commit", "Commit (in the message box)", "Source control", Commit, ["Cmd+Enter"];
    Duplicate => "whiteboard-duplicate", "Duplicate selection", "Whiteboard", Whiteboard, ["Cmd+D"];
}

/// One key chord. `cmd` is ⌘ on macOS and Ctrl elsewhere; `ctrl` is the
/// separate Control key, only meaningful on macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Binding {
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}

impl Binding {
    /// Parse "Cmd+Shift+G", "Ctrl+Alt+F5", "F2". Case-insensitive.
    pub fn parse(s: &str) -> Option<Binding> {
        let mut b = Binding { cmd: false, ctrl: false, alt: false, shift: false, key: Key::A };
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        let (key, mods) = parts.split_last()?;
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "cmd" | "command" | "⌘" => b.cmd = true,
                "ctrl" | "control" => b.ctrl = true,
                "alt" | "option" | "opt" => b.alt = true,
                "shift" => b.shift = true,
                _ => return None,
            }
        }
        b.key = Key::from_name(key).or_else(|| {
            // accept lower-case letters and named keys
            let mut c = key.chars();
            let first = c.next()?.to_ascii_uppercase();
            Key::from_name(&format!("{first}{}", c.as_str()))
        })?;
        Some(b)
    }

    /// The config-file spelling, e.g. "Cmd+Shift+G".
    pub fn to_config(self) -> String {
        let mut s = String::new();
        for (on, name) in [(self.cmd, "Cmd"), (self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")] {
            if on {
                s += name;
                s += "+";
            }
        }
        s + self.key.name()
    }

    /// Human text for this platform: "Shift+⌘G" on macOS, "Ctrl+Shift+G"
    /// elsewhere. (The bundled font has ⌘ but not the other modifier symbols.)
    pub fn text(self, ctx: &Context) -> String {
        self.text_for(ctx.os().is_mac())
    }

    pub fn text_for(self, mac: bool) -> String {
        let key = match self.key {
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight => self.key.name(),
            k => k.symbol_or_name(),
        };
        let mut s = String::new();
        if mac {
            for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Option+"), (self.shift, "Shift+"), (self.cmd, "⌘")] {
                if on {
                    s += name;
                }
            }
        } else {
            for (on, name) in [(self.cmd || self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
                if on {
                    s += name;
                }
            }
        }
        s + key
    }

    /// Does a key press with these modifiers trigger this binding? Every
    /// modifier must match exactly, so ⌘G is not Shift+⌘G.
    pub fn matches(self, key: Key, m: Modifiers, mac: bool) -> bool {
        if key != self.key || m.alt != self.alt || m.shift != self.shift {
            return false;
        }
        if mac {
            m.mac_cmd == self.cmd && m.ctrl == self.ctrl
        } else {
            // there is no separate ⌘: Ctrl is the command key
            (m.ctrl || m.command) == (self.cmd || self.ctrl)
        }
    }

    /// The binding for a key press, as the user pressed it.
    pub fn from_press(key: Key, m: Modifiers, mac: bool) -> Binding {
        if mac {
            Binding { cmd: m.mac_cmd, ctrl: m.ctrl, alt: m.alt, shift: m.shift, key }
        } else {
            Binding { cmd: m.ctrl || m.command, ctrl: false, alt: m.alt, shift: m.shift, key }
        }
    }

    /// Plain keys and Shift+key are for typing; a shortcut needs ⌘, Ctrl or
    /// Alt — except function keys.
    pub fn usable(self) -> bool {
        let function_key = self.key.name().starts_with('F') && self.key.name().len() > 1 && self.key.name()[1..].parse::<u8>().is_ok();
        self.cmd || self.ctrl || self.alt || function_key
    }
}

/// The active bindings: defaults with the user's overrides applied.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    bindings: BTreeMap<Command, Vec<Binding>>,
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap::from_overrides(&BTreeMap::new())
    }
}

impl Keymap {
    /// Build from the config's overrides. Unknown commands and keys that
    /// don't parse are ignored, so an old or hand-edited config still loads.
    pub fn from_overrides(overrides: &BTreeMap<String, Vec<String>>) -> Keymap {
        let mut bindings = BTreeMap::new();
        for &c in Command::ALL {
            let list: Vec<Binding> = match overrides.get(c.id()) {
                Some(v) => v.iter().filter_map(|s| Binding::parse(s)).collect(),
                None => c.defaults().iter().filter_map(|s| Binding::parse(s)).collect(),
            };
            bindings.insert(c, list);
        }
        Keymap { bindings }
    }

    /// A keymap where every command is bound to just `b` (for consuming one
    /// particular binding).
    pub fn single(b: Binding) -> Keymap {
        Keymap { bindings: Command::ALL.iter().map(|&c| (c, vec![b])).collect() }
    }

    pub fn get(&self, c: Command) -> &[Binding] {
        self.bindings.get(&c).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Commands whose scope overlaps `c`'s that already use `b`.
    pub fn conflicts(&self, c: Command, b: Binding) -> Vec<Command> {
        Command::ALL
            .iter()
            .copied()
            .filter(|&o| o != c && o.scope().overlaps(c.scope()) && self.get(o).contains(&b))
            // Compile and Commit share ⌘Enter on purpose (the commit box wins).
            .filter(|&o| !matches!((c, o), (Command::Compile, Command::Commit) | (Command::Commit, Command::Compile)))
            .collect()
    }

    pub fn is_default(&self, c: Command) -> bool {
        let defaults: Vec<Binding> = c.defaults().iter().filter_map(|s| Binding::parse(s)).collect();
        self.get(c) == defaults.as_slice()
    }
}

/// Editing helpers over the config's override map.
pub mod edit {
    use super::*;

    fn set(overrides: &mut BTreeMap<String, Vec<String>>, c: Command, list: &[Binding]) {
        let defaults: Vec<Binding> = c.defaults().iter().filter_map(|s| Binding::parse(s)).collect();
        if list == defaults.as_slice() {
            overrides.remove(c.id());
        } else {
            overrides.insert(c.id().to_string(), list.iter().map(|b| b.to_config()).collect());
        }
    }

    /// Add `b` to `c`, taking it away from any command it conflicts with.
    /// Returns the commands that lost it.
    pub fn add(overrides: &mut BTreeMap<String, Vec<String>>, c: Command, b: Binding) -> Vec<Command> {
        let km = Keymap::from_overrides(overrides);
        let stolen = km.conflicts(c, b);
        for &o in &stolen {
            let list: Vec<Binding> = km.get(o).iter().copied().filter(|x| *x != b).collect();
            set(overrides, o, &list);
        }
        let mut list = km.get(c).to_vec();
        if !list.contains(&b) {
            list.push(b);
        }
        set(overrides, c, &list);
        stolen
    }

    pub fn remove(overrides: &mut BTreeMap<String, Vec<String>>, c: Command, b: Binding) {
        let km = Keymap::from_overrides(overrides);
        let list: Vec<Binding> = km.get(c).iter().copied().filter(|x| *x != b).collect();
        set(overrides, c, &list);
    }

    pub fn reset(overrides: &mut BTreeMap<String, Vec<String>>, c: Command) {
        overrides.remove(c.id());
    }
}

// ---- the active keymap in egui's context ----

fn keymap_id() -> Id {
    Id::unique("thesis-keymap")
}

fn capturing_id() -> Id {
    Id::unique("thesis-keymap-capturing")
}

/// Make `km` the active keymap (cheap when unchanged).
pub fn install(ctx: &Context, km: &Keymap) {
    let current: Option<Arc<Keymap>> = ctx.data(|d| d.get_temp(keymap_id()));
    if current.as_deref() != Some(km) {
        ctx.data_mut(|d| d.insert_temp(keymap_id(), Arc::new(km.clone())));
    }
}

pub fn active(ctx: &Context) -> Arc<Keymap> {
    ctx.data(|d| d.get_temp(keymap_id())).unwrap_or_default()
}

/// While the settings wait for a new key, no shortcut fires.
pub fn set_capturing(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(capturing_id(), on));
}

pub fn capturing(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(capturing_id())).unwrap_or(false)
}

/// Take a press of `b` out of this frame's input, if there is one.
fn take(i: &mut InputState, b: Binding, mac: bool) -> bool {
    let Some(pos) = i.events.iter().position(|e| matches!(e, Event::Key { key, pressed: true, modifiers, .. } if b.matches(*key, *modifiers, mac))) else {
        return false;
    };
    i.events.remove(pos);
    // Option+letter on macOS also types a character ("å"): drop it.
    if b.alt && matches!(i.events.get(pos), Some(Event::Text(_))) {
        i.events.remove(pos);
    }
    true
}

/// Was `c` pressed this frame? Consumes the key press.
pub fn consume(i: &mut InputState, km: &Keymap, c: Command, mac: bool) -> bool {
    km.get(c).iter().any(|&b| take(i, b, mac))
}

/// Was `c` pressed this frame? Consumes the key press.
pub fn pressed(ctx: &Context, c: Command) -> bool {
    if capturing(ctx) {
        return false;
    }
    let km = active(ctx);
    let mac = ctx.os().is_mac();
    ctx.input_mut(|i| consume(i, &km, c, mac))
}

/// The first binding of `c` for display ("⌘S"), or "" when unbound.
pub fn label(ctx: &Context, c: Command) -> String {
    active(ctx).get(c).first().map(|b| b.text(ctx)).unwrap_or_default()
}

/// "Compile (⌘Enter)", or just "Compile" when the command has no key.
pub fn hint(ctx: &Context, text: &str, c: Command) -> String {
    let l = label(ctx, c);
    if l.is_empty() { text.to_string() } else { format!("{text} ({l})") }
}

/// Replace `{key:command-id}` in help text with the current binding.
pub fn fill(ctx: &Context, text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{key:") {
        out += &rest[..start];
        let after = &rest[start + 5..];
        let Some(end) = after.find('}') else {
            out += &rest[start..];
            return out;
        };
        let id = &after[..end];
        let l = Command::from_id(id).map(|c| label(ctx, c)).unwrap_or_default();
        out += if l.is_empty() { "no shortcut" } else { &l };
        rest = &after[end + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_parses_and_round_trips() {
        for &c in Command::ALL {
            assert!(!c.defaults().is_empty(), "{c:?} has a default");
            for d in c.defaults() {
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
        assert!(edit::add(&mut o, Command::Compile, f6).is_empty());
        let km = Keymap::from_overrides(&o);
        assert_eq!(km.get(Command::Compile).len(), 2);
        assert!(!km.is_default(Command::Compile));
        // Taking ⌘S for Compile removes it from Save.
        let cmd_s = Binding::parse("Cmd+S").unwrap();
        assert_eq!(edit::add(&mut o, Command::Compile, cmd_s), vec![Command::Save]);
        let km = Keymap::from_overrides(&o);
        assert!(km.get(Command::Save).is_empty());
        assert!(km.get(Command::Compile).contains(&cmd_s));
        edit::remove(&mut o, Command::Compile, f6);
        edit::remove(&mut o, Command::Compile, cmd_s);
        assert!(Keymap::from_overrides(&o).is_default(Command::Compile));
        assert!(!o.contains_key("compile"), "back to default leaves no override");
        edit::reset(&mut o, Command::Save);
        assert!(o.is_empty());
        // An explicitly empty list means "no shortcut", not "default".
        o.insert("quit".into(), vec![]);
        assert!(Keymap::from_overrides(&o).get(Command::Quit).is_empty());
        // Junk is ignored.
        o.insert("no-such-command".into(), vec!["Cmd+K".into()]);
        o.insert("find".into(), vec!["Bogus+K".into(), "Cmd+K".into()]);
        let km = Keymap::from_overrides(&o);
        assert_eq!(km.get(Command::Find), &[Binding::parse("Cmd+K").unwrap()]);
    }

    #[test]
    fn scopes() {
        // Commit and whiteboard duplicate don't clash with the editor.
        let o = BTreeMap::new();
        let km = Keymap::from_overrides(&o);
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
}
