//! The AI assistant: a chat beside the editor for questions about LaTeX,
//! wording and grammar. It uses the AI preferences (OpenRouter or Groq, see
//! [`crate::ai`]). Nothing is sent until the user presses Send, and only
//! what the panel says it will include goes with the question.

use crate::job::Job;
use crate::logparse::{Diagnostic, Severity};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

mod attachments;
mod proposal;

pub(crate) use attachments::{errors_attachment, file_attachment, library_context, lines_attachment, paper_attachment, selection_attachment, text_attachment};
pub(crate) use proposal::{Change, Proposal, proposal, word_diff};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// Text sent along with a question: part of the open file, or compile errors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    /// What it is, as the panel shows it ("chapters/intro.tex, lines 3–8 (selected)").
    pub label: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// The model that wrote an answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// A conversation put aside with "New chat", to open again later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedChat {
    /// The first question, shortened.
    pub title: String,
    /// Unix seconds of the last message.
    pub updated: u64,
    pub messages: Vec<Message>,
}

/// The project's chats, as kept in `.spine/chats.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatFile {
    pub current: Vec<Message>,
    /// Newest first.
    pub past: Vec<SavedChat>,
}

/// Past chats kept at most.
pub const MAX_PAST_CHATS: usize = 30;

/// One-click requests on the editor's selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickAction {
    Grammar,
    Concise,
    Formal,
    Translate(&'static str),
}

impl QuickAction {
    pub const REWRITES: [QuickAction; 3] = [QuickAction::Grammar, QuickAction::Concise, QuickAction::Formal];
    pub const LANGUAGES: [&'static str; 5] = ["English", "French", "Spanish", "German", "Italian"];

    pub fn label(self) -> String {
        match self {
            QuickAction::Grammar => "Fix grammar and spelling".into(),
            QuickAction::Concise => "Make clearer and more concise".into(),
            QuickAction::Formal => "Make more formal".into(),
            QuickAction::Translate(lang) => format!("Translate into {lang}"),
        }
    }

    /// The question sent with the selection.
    pub fn question(self) -> String {
        let task = match self {
            QuickAction::Grammar => "Fix the grammar, spelling and punctuation of this passage. Change nothing else.".to_string(),
            QuickAction::Concise => "Make this passage clearer and more concise, keeping its meaning.".to_string(),
            QuickAction::Formal => "Make this passage more formal and academic in tone, keeping its meaning.".to_string(),
            QuickAction::Translate(lang) => format!("Translate this passage into {lang}."),
        };
        format!("{task} Keep the LaTeX commands. Give the whole passage, changed, in one code block, then list the main changes in a few short lines.")
    }
}

/// Sends a request, passes each piece of the answer to the callback as it
/// arrives (which returns false to stop), and returns (answer, model):
/// [`crate::ai::chat`], or a stand-in in tests.
pub type Ask = fn(&crate::ai::Access, &Value, &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String>;

pub struct Assistant {
    pub messages: Vec<Message>,
    pub input: String,
    /// Send the selection (or the lines around the cursor) with the question.
    pub attach_text: bool,
    /// Send the errors of the last compile with the question.
    pub attach_errors: bool,
    pub job: Option<Job<(String, String)>>,
    /// The answer so far, as it streams in (thinking included).
    streamed: Arc<Mutex<String>>,
    /// Tells the request on its way to stop.
    stop: Arc<AtomicBool>,
    /// The model asked, for an answer stopped halfway.
    asked_model: String,
    pub error: Option<String>,
    /// Put the keyboard in the question box on the next frame.
    pub focus_input: bool,
    /// The panel was on screen last frame (open, or sliding out).
    pub panel_drawn: bool,
    /// Passages added with "Add to Chatbot" (like VS Code's chat): sent with
    /// the next question instead of the selection or the lines around the cursor.
    pub pinned: Vec<Attachment>,
    /// Conversations put aside with "New chat", newest first.
    pub past: Vec<SavedChat>,
    /// The chats changed: save them.
    pub chats_changed: bool,
    /// The project's papers, by citation key, for the model to cite.
    pub library_context: String,
    pub ask: Ask,
}

impl Default for Assistant {
    fn default() -> Self {
        Self {
            messages: Vec::new(),
            input: String::new(),
            attach_text: true,
            attach_errors: true,
            job: None,
            streamed: Arc::default(),
            stop: Arc::default(),
            asked_model: String::new(),
            error: None,
            focus_input: false,
            panel_drawn: false,
            pinned: Vec::new(),
            past: Vec::new(),
            chats_changed: false,
            library_context: String::new(),
            ask: crate::ai::chat,
        }
    }
}

impl Assistant {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Add the question to the chat and send the conversation.
    pub fn send(&mut self, ctx: &egui::Context, access: crate::ai::Access, model: &str, question: &str, attachments: Vec<Attachment>) {
        self.messages.push(Message { role: Role::User, text: question.trim().to_string(), attachments, model: None });
        self.resend(ctx, access, model);
    }

    /// Send the conversation as it is (again, after an error).
    pub fn resend(&mut self, ctx: &egui::Context, access: crate::ai::Access, model: &str) {
        self.error = None;
        let body = request(model, &self.messages, &self.library_context);
        let ask = self.ask;
        log::info!("AI assistant: asking {model} on {} ({} messages)", access.provider.name(), self.messages.len());
        // Fresh ones, so a stopped request still running can't write into this one.
        let streamed = Arc::new(Mutex::new(String::new()));
        let stop = Arc::new(AtomicBool::new(false));
        self.streamed = streamed.clone();
        self.stop = stop.clone();
        self.asked_model = model.to_string();
        let repaint = ctx.clone();
        self.job = Some(Job::spawn(ctx, move || {
            let mut on_text = |piece: &str| {
                if stop.load(Ordering::Relaxed) {
                    return false;
                }
                streamed.lock().unwrap_or_else(|e| e.into_inner()).push_str(piece);
                repaint.request_repaint();
                true
            };
            ask(&access, &body, &mut on_text)
        }));
    }

    /// The answer so far while it streams in, without the model's thinking.
    pub fn streamed(&self) -> String {
        if self.job.is_none() {
            return String::new();
        }
        let raw = self.streamed.lock().unwrap_or_else(|e| e.into_inner());
        crate::ai::visible_answer(&raw).to_string()
    }

    /// Take the answer if it has arrived. True when a request finished.
    pub fn poll(&mut self) -> bool {
        let Some(result) = self.job.as_ref().and_then(Job::poll) else { return false };
        self.job = None;
        match result {
            Ok((text, model)) => {
                self.messages.push(Message { role: Role::Assistant, text, attachments: Vec::new(), model: Some(model) });
                self.chats_changed = true;
            }
            Err(e) => self.error = Some(e),
        }
        true
    }

    /// Load the project's chats.
    pub fn load(&mut self, file: ChatFile) {
        self.messages = file.current;
        self.past = file.past;
    }

    /// The chats to save.
    pub fn file(&self) -> ChatFile {
        ChatFile { current: self.messages.clone(), past: self.past.clone() }
    }

    /// Put the conversation aside (in `past`) and start a new one.
    pub fn new_chat(&mut self) {
        let messages = std::mem::take(&mut self.messages);
        if let Some(first) = messages.iter().find(|m| m.role == Role::User) {
            let title: String = first.text.lines().next().unwrap_or("").chars().take(60).collect();
            self.past.insert(0, SavedChat { title, updated: crate::library::now_unix(), messages });
            self.past.truncate(MAX_PAST_CHATS);
        }
        self.clear();
    }

    /// Open a past conversation again; the current one is put aside.
    pub fn open_past(&mut self, i: usize) {
        if i >= self.past.len() {
            return;
        }
        let chat = self.past.remove(i);
        self.new_chat();
        self.messages = chat.messages;
        self.chats_changed = true;
    }

    /// Forget a past conversation.
    pub fn delete_past(&mut self, i: usize) {
        if i < self.past.len() {
            self.past.remove(i);
            self.chats_changed = true;
        }
    }

    /// Stop the answer: what has arrived stays in the chat.
    pub fn cancel(&mut self) {
        let so_far = self.streamed().trim().to_string();
        self.stop_request();
        if !so_far.is_empty() {
            let model = format!("{}, stopped", self.asked_model);
            self.messages.push(Message { role: Role::Assistant, text: so_far, attachments: Vec::new(), model: Some(model) });
            self.chats_changed = true;
        }
    }

    fn stop_request(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.job = None;
    }

    /// Start a new conversation.
    pub fn clear(&mut self) {
        self.messages.clear();
        self.stop_request();
        self.error = None;
        self.chats_changed = true;
    }

    /// Add a passage for the next question. False if it is there already.
    pub fn pin(&mut self, a: Attachment) -> bool {
        if self.pinned.contains(&a) {
            return false;
        }
        self.pinned.push(a);
        true
    }

    /// What goes with the next question: the pinned passages, else the
    /// automatic one (selection or lines around the cursor) if ticked; and the
    /// compile errors if ticked. Pinned passages are used up.
    pub fn take_attachments(&mut self, automatic: Option<Attachment>, errors: Option<Attachment>) -> Vec<Attachment> {
        let mut out = std::mem::take(&mut self.pinned);
        if out.is_empty()
            && self.attach_text
            && let Some(a) = automatic
        {
            out.push(a);
        }
        if self.attach_errors
            && let Some(a) = errors
        {
            out.push(a);
        }
        out
    }
}

// ---------------------------------------------------------------- request

const SYSTEM: &str = "You are the writing assistant of Spine, an editor in which someone writes their project in LaTeX. Answer questions about LaTeX (commands, packages, environments, figures, tables, bibliographies, compile errors) and about the wording, grammar, spelling and style of the text.

Rules:
- Be brief and concrete. Answer in the language of the question.
- Put LaTeX code, or a corrected passage the student can paste, in a fenced code block (```latex). One block per piece of text to paste, with nothing in it but that text.
- When correcting text, keep the LaTeX commands, the meaning and the author's voice; then list the main changes in a few short lines.
- Plain text outside code blocks: no headings, tables or bold.
- Text the student attached is between <<< and >>>. Compile errors come from the TeX log.
- Don't invent packages, commands or references. Say so when you aren't sure.
- Cite only with the citation keys of the student's papers, listed below or attached (\\cite{key}). Never make up a key or a paper: say when none of the papers fits.";

/// The latest messages sent at most, so a long chat stays small.
const MAX_HISTORY: usize = 16;
/// Attachments are sent with the latest questions only; older ones are named.
const ATTACHMENTS_KEPT: usize = 2;
/// Characters of attached text at most.
pub const MAX_ATTACHED_CHARS: usize = 8_000;
/// Characters of a whole attached file at most: about 6,000 tokens, within
/// what Groq's free plan takes in a minute (as for paper overviews).
pub const MAX_FILE_CHARS: usize = crate::ai::GROQ_MAX_PAPER_CHARS;
/// Lines before and after the cursor sent when nothing is selected.
pub const LINES_AROUND: usize = 10;
const MAX_ANSWER_TOKENS: u32 = 2000;

/// The chat request for the conversation so far; `library` lists the
/// project's papers (see [`library_context`]).
pub fn request(model: &str, messages: &[Message], library: &str) -> Value {
    let mut start = messages.len().saturating_sub(MAX_HISTORY);
    // The history starts with a question.
    while messages.get(start).is_some_and(|m| m.role == Role::Assistant) {
        start += 1;
    }
    let recent = messages.iter().enumerate().filter(|(_, m)| m.role == Role::User).map(|(i, _)| i).rev().nth(ATTACHMENTS_KEPT - 1).unwrap_or(0);
    let system = if library.is_empty() { SYSTEM.to_string() } else { format!("{SYSTEM}\n\nThe student's papers (citation key: authors, year, title):\n{library}") };
    let mut sent = vec![json!({ "role": "system", "content": system })];
    for (i, m) in messages.iter().enumerate().skip(start) {
        let role = match m.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        let mut content = m.text.clone();
        for a in &m.attachments {
            if i >= recent {
                content.push_str(&format!("\n\n{}:\n<<<\n{}\n>>>", a.label, a.text));
            } else {
                content.push_str(&format!("\n\n(Attached then: {}.)", a.label));
            }
        }
        sent.push(json!({ "role": role, "content": content }));
    }
    json!({
        "model": model,
        "messages": sent,
        "max_tokens": MAX_ANSWER_TOKENS,
        "temperature": 0.3,
        "reasoning": { "effort": "low", "exclude": true },
    })
}

/// Tokens the next request would send, roughly: the system text, the
/// history and the question with its attachments.
pub fn request_tokens(messages: &[Message], library: &str, question: &str, attachments: &[Attachment]) -> usize {
    let mut all = messages.to_vec();
    all.push(Message { role: Role::User, text: question.to_string(), attachments: attachments.to_vec(), model: None });
    let body = request("m", &all, library);
    let chars: usize = body["messages"].as_array().into_iter().flatten().filter_map(|m| m["content"].as_str()).map(|c| c.chars().count()).sum();
    crate::ai::estimate_tokens(chars)
}

/// Tokens of one attachment, roughly.
pub fn attachment_tokens(a: &Attachment) -> usize {
    crate::ai::estimate_tokens(a.text.chars().count() + a.label.len())
}

/// "3.2k", for token counts.
pub fn short_count(n: usize) -> String {
    if n < 1000 { n.to_string() } else { format!("{:.1}k", n as f32 / 1000.0).replace(".0k", "k") }
}

// ---------------------------------------------------------------- attachments

// ---------------------------------------------------------------- answers

/// A part of an answer: prose, or a code block the student can copy or insert.
#[derive(Debug, PartialEq)]
pub enum Piece {
    Text(String),
    Code(String),
}

/// Split an answer into prose and fenced code blocks. Markdown a model adds
/// anyway (headings, bold, bullets) is tidied in the prose.
pub fn pieces(answer: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut prose: Vec<String> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let flush_prose = |prose: &mut Vec<String>, out: &mut Vec<Piece>| {
        let text = prose.join("\n").trim().to_string();
        if !text.is_empty() {
            out.push(Piece::Text(text));
        }
        prose.clear();
    };
    for line in answer.lines() {
        let fence = line.trim_start().starts_with("```");
        match &mut code {
            Some(lines) if fence => {
                out.push(Piece::Code(lines.join("\n")));
                code = None;
            }
            Some(lines) => lines.push(line),
            None if fence => {
                flush_prose(&mut prose, &mut out);
                code = Some(Vec::new());
            }
            None => {
                // At most one blank line in a row.
                if line.trim().is_empty() && prose.last().is_none_or(|l| l.is_empty()) {
                    continue;
                }
                prose.push(tidy_line(line));
            }
        }
    }
    // An unfinished block (the answer was cut off).
    if let Some(lines) = code {
        out.push(Piece::Code(lines.join("\n")));
    }
    flush_prose(&mut prose, &mut out);
    out
}

fn tidy_line(line: &str) -> String {
    let t = line.trim_end();
    let body = t.trim_start();
    let t = if body.starts_with('#') { body.trim_start_matches('#').trim_start() } else { t };
    let t = t.replace("**", "").replace("__", "");
    match t.trim_start().strip_prefix("- ").or_else(|| t.trim_start().strip_prefix("* ")) {
        Some(rest) => format!("{}• {rest}", &t[..t.len() - t.trim_start().len()]),
        None => t,
    }
}

// ---------------------------------------------------------------- proposed changes

#[cfg(test)]
mod tests;
