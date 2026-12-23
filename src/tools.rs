//! The tools in the sidebar: their order, which the user sets by dragging the
//! icons, and which ones show. ⌘1, ⌘2… open the icons shown, from the top.

use crate::config::AppConfig;
use crate::keymap::{Command, Keymap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Write,
    Library,
    Grapher,
    Git,
    Whiteboard,
    Calendar,
}

impl Tool {
    /// Every tool, in the default order.
    pub const ALL: [Tool; 6] = [Tool::Write, Tool::Library, Tool::Grapher, Tool::Git, Tool::Whiteboard, Tool::Calendar];

    /// Stable name used in the config file.
    pub fn id(self) -> &'static str {
        match self {
            Tool::Write => "write",
            Tool::Library => "library",
            Tool::Grapher => "grapher",
            Tool::Git => "git",
            Tool::Whiteboard => "whiteboard",
            Tool::Calendar => "calendar",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Write => "Write",
            Tool::Library => "Library",
            Tool::Grapher => "Function grapher",
            Tool::Git => "Source control",
            Tool::Whiteboard => "Whiteboard",
            Tool::Calendar => "Calendar",
        }
    }

    /// The command that opens it.
    pub fn command(self) -> Command {
        match self {
            Tool::Write => Command::ViewWrite,
            Tool::Library => Command::ViewLibrary,
            Tool::Grapher => Command::ViewGrapher,
            Tool::Git => Command::ViewGit,
            Tool::Whiteboard => Command::ViewWhiteboard,
            Tool::Calendar => Command::ViewCalendar,
        }
    }

    /// Write always shows; the others can be hidden.
    pub fn can_hide(self) -> bool {
        self != Tool::Write
    }
}

impl AppConfig {
    /// Every tool in the user's order. Tools the config doesn't list come
    /// last, in the default order.
    pub fn tools(&self) -> Vec<Tool> {
        let mut order: Vec<Tool> = Vec::new();
        let listed = self.tool_order.iter().filter_map(|id| Tool::ALL.into_iter().find(|t| t.id() == id));
        for t in listed.chain(Tool::ALL) {
            if !order.contains(&t) {
                order.push(t);
            }
        }
        order
    }

    /// The tools in the sidebar, from the top.
    pub fn shown_tools(&self) -> Vec<Tool> {
        self.tools().into_iter().filter(|&t| self.shows_tool(t)).collect()
    }

    pub fn shows_tool(&self, tool: Tool) -> bool {
        !tool.can_hide() || !self.hidden_tools.iter().any(|t| t == tool.id())
    }

    pub fn set_tool_shown(&mut self, tool: Tool, shown: bool) {
        self.hidden_tools.retain(|t| t != tool.id());
        if !shown {
            self.hidden_tools.push(tool.id().to_string());
        }
    }

    /// Move `tool` just above `before`, or below every tool shown.
    pub fn move_tool(&mut self, tool: Tool, before: Option<Tool>) {
        if before == Some(tool) {
            return;
        }
        let mut order = self.tools();
        order.retain(|&t| t != tool);
        let at = match before {
            Some(b) => order.iter().position(|&t| t == b),
            None => order.iter().rposition(|&t| self.shows_tool(t)).map(|i| i + 1),
        };
        order.insert(at.unwrap_or(order.len()), tool);
        self.tool_order = if order == Tool::ALL { Vec::new() } else { order.iter().map(|t| t.id().to_string()).collect() };
    }

    /// The commands ⌘1, ⌘2… run, in order.
    pub fn numbered_commands(&self) -> Vec<Command> {
        self.shown_tools().into_iter().map(Tool::command).collect()
    }

    /// The shortcuts in use: the user's, and the numbers of the sidebar.
    pub fn keymap(&self) -> Keymap {
        Keymap::new(&self.keybindings, &self.numbered_commands())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Tool::*;

    #[test]
    fn order_and_hidden_tools() {
        let mut c = AppConfig::default();
        assert_eq!(c.tools(), Tool::ALL);
        c.move_tool(Write, Some(Git));
        assert_eq!(c.tools(), [Library, Grapher, Write, Git, Whiteboard, Calendar]);
        c.move_tool(Library, None);
        assert_eq!(c.tools(), [Grapher, Write, Git, Whiteboard, Calendar, Library]);
        // Below the last one shown, not below the hidden ones.
        c.set_tool_shown(Library, false);
        c.set_tool_shown(Git, false);
        c.move_tool(Grapher, None);
        assert_eq!(c.tools(), [Write, Git, Whiteboard, Calendar, Grapher, Library]);
        assert_eq!(c.shown_tools(), [Write, Whiteboard, Calendar, Grapher]);
        assert_eq!(c.numbered_commands(), [Command::ViewWrite, Command::ViewWhiteboard, Command::ViewCalendar, Command::ViewGrapher]);
        // Back in the default order, nothing is stored.
        for t in Tool::ALL {
            c.set_tool_shown(t, true);
        }
        for t in Tool::ALL {
            c.move_tool(t, None);
        }
        assert!(c.tool_order.is_empty());
    }

    #[test]
    fn an_odd_order_in_the_file_still_works() {
        let ids = ["git", "future-tool", "git", "write"].map(String::from).to_vec();
        let c = AppConfig { tool_order: ids, hidden_tools: vec!["write".into()], ..Default::default() };
        assert_eq!(c.tools(), [Git, Write, Library, Grapher, Whiteboard, Calendar]);
        assert!(c.shows_tool(Write), "Write can't be hidden");
    }
}
