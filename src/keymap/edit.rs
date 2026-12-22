//! Editing helpers over the config's override map. `tools` are the commands
//! of the icons shown in the sidebar, whose places give their ⌘+number.

use super::*;

fn set(overrides: &mut Overrides, c: Command, list: Vec<String>) {
    if list == c.defaults() {
        overrides.remove(c.id());
    } else {
        overrides.insert(c.id().to_string(), list);
    }
}

/// Add `b` to `c`, taking it away from any command it conflicts with.
/// Returns the commands that lost it.
pub fn add(overrides: &mut Overrides, tools: &[Command], c: Command, b: Binding) -> Vec<Command> {
    let km = Keymap::new(overrides, tools);
    let stolen = km.conflicts(c, b);
    for &o in &stolen {
        // A sidebar number stays in the list: `b` wins over it while it's used.
        let list = entries(overrides, o).into_iter().filter(|s| Binding::parse(s) != Some(b)).collect();
        set(overrides, o, list);
    }
    if !km.get(c).contains(&b) {
        let mut list = entries(overrides, c);
        list.push(b.to_config());
        set(overrides, c, list);
    }
    stolen
}

pub fn remove(overrides: &mut Overrides, tools: &[Command], c: Command, b: Binding) {
    let is_place = place(tools, c) == Some(b);
    let list = entries(overrides, c).into_iter().filter(|s| Binding::parse(s) != Some(b) && !(is_place && s == PLACE)).collect();
    set(overrides, c, list);
}

pub fn reset(overrides: &mut Overrides, c: Command) {
    overrides.remove(c.id());
}
