//! Rebindable keyboard shortcuts.
//!
//! Every app command has default bindings here; the user's changes are
//! stored in the config as overrides (`command id → ["Cmd+Shift+G", …]`), so
//! new defaults in later versions still reach anyone who hasn't changed
//! that command. The active keymap lives in egui's context data, so any
//! view can ask `keymap::pressed(ctx, Command::Save)` or show the
//! binding with `keymap::label(ctx, Command::Save)`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use egui::{Context, Event, Id, InputState, Key, Modifiers};

pub mod edit;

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
    /// The editor, the whiteboard and the library (undo, redo).
    Undoable,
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
            (Undoable, Editor | Whiteboard | Undoable) | (Editor | Whiteboard, Undoable) => true,
            // The commit box handles ⌘Enter before the app does, so it may share keys with editor commands; likewise the whiteboard.
            (a, b) => a == b,
        }
    }
}

macro_rules! commands {
    ($( $v:ident => $id:literal, $label:literal, $group:literal, $scope:ident, [$($def:expr),*] ;)*) => {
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
    Undo => "undo", "Undo", "Editing", Undoable, ["Cmd+Z"];
    Redo => "redo", "Redo", "Editing", Undoable, ["Cmd+Shift+Z", "Cmd+Y"];
    ToggleComment => "toggle-comment", "Toggle comment", "Editing", Editor, ["Cmd+Slash"];
    FormatDocument => "format-document", "Format document", "Editing", Thesis, ["Alt+Shift+F"];
    Bold => "bold", "Bold (\\textbf)", "Formatting", Editor, ["Cmd+B"];
    Italic => "italic", "Italic (\\textit)", "Formatting", Editor, ["Cmd+I"];
    Underline => "underline", "Underline (\\underline)", "Formatting", Editor, ["Cmd+U"];
    Emphasis => "emphasis", "Emphasis (\\emph)", "Formatting", Editor, ["Cmd+E"];
    Monospace => "monospace", "Monospace (\\texttt)", "Formatting", Editor, ["Cmd+Shift+M"];
    Find => "find", "Find and replace", "Editing", Thesis, ["Cmd+F"];
    SearchProject => "search-project", "Search and replace in all files", "Editing", Thesis, ["Cmd+Shift+F"];
    FindNext => "find-next", "Find next", "Editing", Thesis, ["Cmd+G"];
    FindPrevious => "find-previous", "Find previous", "Editing", Thesis, ["Cmd+Shift+G"];
    InsertCitation => "insert-citation", "Insert citation", "Editing", Thesis, ["Cmd+Shift+C"];
    Rename => "rename-symbol", "Rename label or citation key", "Editing", Thesis, ["F2"];
    ShowInPdf => "show-in-pdf", "Show cursor position in PDF", "Editing", Thesis, ["Cmd+J"];
    ToggleAssistant => "toggle-assistant", "Show or hide the chatbot", "Editing", Thesis, ["Cmd+Shift+A"];
    AddToAssistant => "add-to-assistant", "Add the selection to the chatbot", "Editing", Thesis, ["Cmd+L"];
    CloseTab => "close-tab", "Close tab", "Editing", Thesis, ["Cmd+W"];
    ViewWrite => "view-write", "Go to Write", "Navigation", Thesis, [PLACE];
    ViewLibrary => "view-library", "Go to Library", "Navigation", Thesis, [PLACE];
    ViewGit => "view-git", "Go to Source control", "Navigation", Thesis, [PLACE];
    ViewWhiteboard => "view-whiteboard", "Go to Whiteboard", "Navigation", Thesis, [PLACE];
    ViewGrapher => "view-grapher", "Go to Function grapher", "Navigation", Thesis, [PLACE];
    ViewCalendar => "view-calendar", "Go to Calendar", "Navigation", Thesis, [PLACE];
    NewThesis => "new-thesis", "New project", "Project", Global, ["Cmd+N"];
    OpenThesis => "open-thesis", "Open project", "Project", Global, ["Cmd+O"];
    AddPaper => "add-paper", "Add paper", "Project", Thesis, ["Cmd+Shift+N"];
    Quit => "quit", "Quit", "Project", Global, ["Cmd+Q"];
    Commit => "commit", "Commit (in the message box)", "Source control", Commit, ["Cmd+Enter"];
    Duplicate => "whiteboard-duplicate", "Duplicate selection", "Whiteboard", Whiteboard, ["Cmd+D"];
}

/// One key chord. `cmd` is ⌘ on macOS and Ctrl elsewhere; `ctrl` is the
/// separate Control key, only meaningful on macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

/// The keys the user changed: command id → bindings.
pub type Overrides = BTreeMap<String, Vec<String>>;

/// The key of a sidebar tool's place, in the defaults and in the config:
/// ⌘1 for the first icon, ⌘2 for the second… It moves with the icon.
pub const PLACE: &str = "Cmd+Place";

/// The ⌘+number of `c`: its place among `tools`, the commands of the icons
/// shown in the sidebar, from the top.
fn place(tools: &[Command], c: Command) -> Option<Binding> {
    let n = tools.iter().position(|&t| t == c)? + 1;
    if n <= 9 { Binding::parse(&format!("Cmd+{n}")) } else { None }
}

/// The keys of `c` as the config writes them: the user's, or the defaults.
fn entries(overrides: &Overrides, c: Command) -> Vec<String> {
    overrides.get(c.id()).cloned().unwrap_or_else(|| c.defaults().iter().map(|d| d.to_string()).collect())
}

/// The active bindings: defaults with the user's overrides applied.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    bindings: BTreeMap<Command, Vec<Binding>>,
    /// Commands whose keys the user changed.
    changed: BTreeSet<Command>,
}

impl Default for Keymap {
    fn default() -> Self {
        crate::config::AppConfig::default().keymap()
    }
}

impl Keymap {
    /// Build from the config's overrides and the tools shown in the sidebar,
    /// from the top. Unknown commands and keys that don't parse are ignored,
    /// so an old or hand-edited config still loads. A key the user chose wins
    /// over a sidebar number: the tool in that place then has no number.
    pub fn new(overrides: &Overrides, tools: &[Command]) -> Keymap {
        let chosen: BTreeSet<(Command, Binding)> =
            Command::ALL.iter().flat_map(|&c| entries(overrides, c).into_iter().filter_map(move |s| Some((c, Binding::parse(&s)?)))).collect();
        let free = |c: Command, b: &Binding| !chosen.iter().any(|(o, k)| k == b && (*o == c || o.scope().overlaps(c.scope())));
        let mut bindings = BTreeMap::new();
        let mut changed = BTreeSet::new();
        for &c in Command::ALL {
            let entries = entries(overrides, c);
            if entries != c.defaults() {
                changed.insert(c);
            }
            let key = |s: &String| if s == PLACE { place(tools, c).filter(|b| free(c, b)) } else { Binding::parse(s) };
            bindings.insert(c, entries.iter().filter_map(key).collect());
        }
        Keymap { bindings, changed }
    }

    /// A keymap where every command is bound to just `b` (for consuming one
    /// particular binding).
    pub fn single(b: Binding) -> Keymap {
        Keymap { bindings: Command::ALL.iter().map(|&c| (c, vec![b])).collect(), changed: BTreeSet::new() }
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
        !self.changed.contains(&c)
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
mod tests;
