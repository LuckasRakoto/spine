//! The Chatbot panel beside the editor: a chat about LaTeX, wording and
//! grammar (see [`crate::assistant`]).

use crate::app::{View, WsState};
use crate::assistant::{Change, Piece, Proposal, QuickAction, Role};
use std::sync::Arc;
use egui::{Key, Modifiers};

mod blocks;
mod panel;

use blocks::{size_meter, code_text, cached_proposal, proposal_block, error_box, code_block};

/// Questions to start from, shown in an empty chat.
const EXAMPLES: &[&str] = &[
    "Check the grammar and spelling of the selected text.",
    "Make the selected paragraph clearer and more concise.",
    "How do I put two figures side by side, each with its own caption?",
    "How do I make a table with booktabs that fits the page width?",
];

/// What the user did in the panel this frame.
enum Action {
    Send,
    Insert(String),
    /// Put the code in place of the passage it rewrites: (passage, code).
    Apply(String, String),
    Copy(String),
    Example(&'static str),
    Retry,
    Cancel,
    Clear,
    Close,
    OpenSettings,
    AddSelection,
    AddFile(String),
    AddPaper(u64),
    Quick(QuickAction),
    OpenPast(usize),
    DeletePast(usize),
    Unpin(usize),
}

impl WsState {
    /// Show or hide the panel; it takes the keyboard when shown.
    pub fn set_assistant_shown(&mut self, show: bool) {
        self.show_assistant = show;
        self.assistant.focus_input = show;
    }

    /// The editor's selection, for the next question (⌘L or the editor's
    /// menu, like VS Code's "Add selection to chat").
    pub fn add_selection_to_assistant(&mut self) {
        let Some(a) = self.editor.active_doc().and_then(|d| crate::assistant::selection_attachment(&d.rel, &d.text, d.selection.clone())) else {
            self.toasts.info("Select some text in the editor first.");
            return;
        };
        if !self.assistant.pin(a) {
            self.toasts.info("That passage is already in the chatbot.");
        }
        self.set_assistant_shown(true);
    }

    /// A whole file of the thesis (`rel`), for the next question: its text in
    /// the editor when open (unsaved changes included), else on disk.
    pub fn add_file_to_assistant(&mut self, rel: &str) {
        let path = self.ws.root.join(rel);
        if !crate::workspace::is_text_file(&path) {
            self.toasts.info(format!("{rel} isn't a text file the chatbot can read."));
            return;
        }
        let text = match self.editor.text_of(&path) {
            Some(t) => t.to_string(),
            None => match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    self.toasts.error(format!("Could not read {rel}: {e}"));
                    return;
                }
            },
        };
        let Some(a) = crate::assistant::file_attachment(rel, &text) else {
            self.toasts.info(format!("{rel} is empty."));
            return;
        };
        if text.chars().count() > crate::assistant::MAX_FILE_CHARS {
            self.toasts.info(format!("{rel} is long: only its first part goes to the chatbot. Select a passage to ask about a later one."));
        }
        if !self.assistant.pin(a) {
            self.toasts.info(format!("{rel} is already in the chatbot."));
        }
        self.set_assistant_shown(true);
    }

    fn chats_path(&self) -> std::path::PathBuf {
        self.ws.meta_dir().join("chats.json")
    }

    /// The project's conversations, as they were when it was last closed.
    pub fn load_chats(&mut self) {
        let path = self.chats_path();
        match std::fs::read_to_string(&path) {
            Ok(s) => match serde_json::from_str::<crate::assistant::ChatFile>(&s) {
                Ok(f) => self.assistant.load(f),
                Err(e) => log::warn!("{}: {e}", path.display()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log::warn!("{}: {e}", path.display()),
        }
    }

    /// Keep the conversations in the project (`.spine/chats.json`).
    pub fn save_chats(&mut self) {
        let path = self.chats_path();
        let file = self.assistant.file();
        let result = std::fs::create_dir_all(self.ws.meta_dir())
            .map_err(|e| e.to_string())
            .and_then(|_| serde_json::to_string_pretty(&file).map_err(|e| e.to_string()))
            .and_then(|json| crate::fsutil::write_atomic(&path, json.as_bytes()).map_err(|e| e.to_string()));
        if let Err(e) = result {
            log::warn!("could not save the chats: {e}");
        }
    }

    /// A paper of the library, for the next question.
    pub fn add_paper_to_assistant(&mut self, id: u64) {
        let Some(p) = self.library.get(id) else { return };
        // Without an overview, the start of the PDF says what the paper is.
        let text = match (&p.ai_overview, &p.pdf) {
            (None, Some(rel)) => crate::ai::pdf_text(&self.ws.root.join(rel)).ok(),
            _ => None,
        };
        let a = crate::assistant::paper_attachment(p, text.as_deref());
        if !self.assistant.pin(a) {
            self.toasts.info("That paper is already in the chatbot.");
        }
        self.set_assistant_shown(true);
    }

    /// Ask about the selection in one click (the editor's menu or the panel).
    pub fn quick_action(&mut self, ctx: &egui::Context, a: QuickAction) {
        let Some(sel) = self.editor.active_doc().and_then(|d| crate::assistant::selection_attachment(&d.rel, &d.text, d.selection.clone())) else {
            self.toasts.info("Select some text in the editor first.");
            return;
        };
        self.ask_now(ctx, a.question(), vec![sel]);
    }

    /// Explain a compile error, with the lines around it so the answer can
    /// correct them (the file is opened there).
    pub fn explain_diagnostic(&mut self, ctx: &egui::Context, d: &crate::logparse::Diagnostic) {
        let mut attachments = Vec::new();
        let loc = match (&d.file, d.line) {
            (Some(f), Some(l)) => format!("{f}:{l}: "),
            (Some(f), None) => format!("{f}: "),
            _ => String::new(),
        };
        attachments.push(crate::assistant::Attachment { label: "the error".into(), text: format!("{loc}{}", d.message) });
        if let (Some(f), Some(line)) = (&d.file, d.line) {
            let path = self.resolve_source(f);
            if path.is_file() {
                self.open_file(&path, Some(line));
                if let Some(doc) = self.editor.active_doc()
                    && let Some(a) = crate::assistant::lines_attachment(&doc.rel, &doc.text, line.saturating_sub(3), line + 3, "around the error")
                {
                    attachments.push(a);
                }
            }
        }
        let question = "Explain this compile error in plain words and how to fix it. If the fix is in the lines shown, give all those lines, corrected, in one code block.";
        self.ask_now(ctx, question.to_string(), attachments);
    }

    /// Open the panel and send `question` with `attachments` at once; without
    /// a key, leave them in the panel to send once one is added.
    fn ask_now(&mut self, ctx: &egui::Context, question: String, attachments: Vec<crate::assistant::Attachment>) {
        self.set_assistant_shown(true);
        let access = self.ai.access();
        match access {
            Some(access) if !self.assistant.busy() => {
                self.assistant.library_context = crate::assistant::library_context(&self.library.papers);
                let model = self.ai.model().to_string();
                self.assistant.send(ctx, access, &model, &question, attachments);
            }
            _ => {
                for a in attachments {
                    self.assistant.pin(a);
                }
                self.assistant.input = question;
            }
        }
    }

    /// "47 of 50 free requests left today", for OpenRouter's free models,
    /// once the key's details are known (they are fetched again after each answer).
    fn free_requests_left(&mut self, ctx: &egui::Context) -> Option<String> {
        if self.ai.provider != crate::ai::Provider::OpenRouter || !self.show_assistant {
            return None;
        }
        let model = self.ai.model();
        if !(model.ends_with(":free") || model == crate::ai::DEFAULT_MODEL) {
            return None;
        }
        let key = self.ai.key()?;
        if self.prefs.ai.checked_key.as_ref() != Some(&key) {
            self.prefs.ai.refresh(ctx, key);
        }
        let Some(Ok(info)) = &self.prefs.ai.account else { return None };
        let f = info.free_model_daily_requests.as_ref()?;
        let limit = f.limit.map_or(info.free_daily_limit(), |l| l as u32);
        let left = f.remaining.map_or(limit.saturating_sub(f.used.unwrap_or(0.0) as u32), |r| r as u32);
        Some(match left {
            0 => "No free requests left today: they come back when the daily limit resets.".to_string(),
            1 => format!("1 of {limit} free requests left today."),
            n => format!("{n} of {limit} free requests left today."),
        })
    }

    /// The thesis's text files, for the "+ Add file" menu: the open file first.
    fn text_files(&self) -> Vec<String> {
        fn walk(nodes: &[crate::workspace::FileNode], out: &mut Vec<String>) {
            for n in nodes {
                if n.is_dir {
                    walk(&n.children, out);
                } else if crate::workspace::is_text_file(std::path::Path::new(&n.rel)) {
                    out.push(n.rel.clone());
                }
            }
        }
        let mut files = Vec::new();
        walk(&self.file_tree, &mut files);
        if let Some(active) = self.editor.active_doc().map(|d| d.rel.clone())
            && let Some(i) = files.iter().position(|f| *f == active)
        {
            let f = files.remove(i);
            files.insert(0, f);
        }
        files
    }
}
