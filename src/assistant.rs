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

/// At most `max` bytes of `s`, cut at a character, with "…" when cut.
fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

fn lines_label(a: usize, b: usize) -> String {
    if a == b { format!("line {a}") } else { format!("lines {a}–{b}") }
}

/// The selection in `text` (byte range), or the lines around the cursor
/// (`selection.end`) when nothing is selected. `None` for an empty file.
pub fn text_attachment(rel: &str, text: &str, selection: Range<usize>) -> Option<Attachment> {
    if let Some(mut a) = selection_attachment(rel, text, selection.clone()) {
        a.label.push_str(" (selected)");
        return Some(a);
    }
    let end = selection.end.min(text.len());
    if !text.is_char_boundary(end) || text.trim().is_empty() {
        return None;
    }
    let cursor = crate::editor::line_of_byte(text, end);
    let last = text.lines().count().max(1);
    let (a, b) = (cursor.saturating_sub(LINES_AROUND).max(1), (cursor + LINES_AROUND).min(last));
    let around: Vec<&str> = text.lines().skip(a - 1).take(b + 1 - a).collect();
    Some(Attachment { label: format!("{rel}, {} (around the cursor, on line {cursor})", lines_label(a, b)), text: clip(&around.join("\n"), MAX_ATTACHED_CHARS) })
}

/// A whole file, cut after [`MAX_FILE_CHARS`] characters (the label says
/// so); `None` for an empty file.
pub fn file_attachment(rel: &str, text: &str) -> Option<Attachment> {
    if text.trim().is_empty() {
        return None;
    }
    let total = text.chars().count();
    if total <= MAX_FILE_CHARS {
        return Some(Attachment { label: format!("{rel} (whole file)"), text: text.to_string() });
    }
    let end = text.char_indices().nth(MAX_FILE_CHARS).map_or(text.len(), |(i, _)| i);
    let thousands = |n: usize| {
        let s = n.to_string();
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        out
    };
    Some(Attachment {
        label: format!("{rel} (first {} of {} characters)", thousands(MAX_FILE_CHARS), thousands(total)),
        text: format!("{}…", &text[..end]),
    })
}

/// The selected text (byte range in `text`), named by file and lines; `None`
/// when nothing (or only blanks) is selected.
pub fn selection_attachment(rel: &str, text: &str, selection: Range<usize>) -> Option<Attachment> {
    let (start, end) = (selection.start.min(text.len()), selection.end.min(text.len()));
    if start >= end || !text.is_char_boundary(start) || !text.is_char_boundary(end) || text[start..end].trim().is_empty() {
        return None;
    }
    let line_of = |b: usize| crate::editor::line_of_byte(text, b);
    let (a, b) = (line_of(start), line_of(end - 1));
    Some(Attachment { label: format!("{rel}, {}", lines_label(a, b)), text: clip(&text[start..end], MAX_ATTACHED_CHARS) })
}

/// Lines `a`–`b` (1-based, inclusive) of `text`, exactly as they are (so a
/// corrected version can replace them), with `why` in the label.
pub fn lines_attachment(rel: &str, text: &str, a: usize, b: usize, why: &str) -> Option<Attachment> {
    let last = text.lines().count().max(1);
    let (a, b) = (a.clamp(1, last), b.clamp(1, last));
    let start = crate::editor::line_start_byte(text, a);
    let end = text[crate::editor::line_start_byte(text, b)..].find('\n').map_or(text.len(), |n| crate::editor::line_start_byte(text, b) + n);
    let slice = &text[start..end];
    if slice.trim().is_empty() {
        return None;
    }
    Some(Attachment { label: format!("{rel}, {} ({why})", lines_label(a, b)), text: clip(slice, MAX_ATTACHED_CHARS) })
}

/// Characters of a paper's text sent at most, when it has no overview.
pub const MAX_PAPER_TEXT_CHARS: usize = 12_000;

/// A paper of the library, for a question: what the bibliography, the
/// student's notes and the AI overview say, or else the start of its text.
pub fn paper_attachment(p: &crate::library::Paper, pdf_text: Option<&str>) -> Attachment {
    let plain = |f: &str| crate::bibtex::latex_to_plain(p.entry.get(f));
    let title = crate::bibtex::latex_to_plain(&p.entry.display_title());
    let mut text = format!("Citation key: {}\nTitle: {title}\n", p.entry.key);
    for (label, value) in [("Authors", plain("author").replace(" and ", "; ")), ("Year", plain("year")), ("Abstract", plain("abstract"))] {
        if !value.trim().is_empty() {
            text.push_str(&format!("{label}: {}\n", value.trim()));
        }
    }
    for (label, value) in [("The student's notes", &p.notes), ("The student's ideas", &p.ideas)] {
        if !value.trim().is_empty() {
            text.push_str(&format!("{label}: {}\n", value.trim()));
        }
    }
    if let Some(o) = &p.ai_overview {
        text.push_str(&format!("Overview:\n{}\n", o.text));
    } else if let Some(t) = pdf_text {
        text.push_str(&format!("Start of the paper:\n{}\n", crate::ai::prepare_text_within(t, MAX_PAPER_TEXT_CHARS)));
    }
    Attachment { label: format!("paper {} ({})", p.entry.key, clip(&title, 60)), text: text.trim_end().to_string() }
}

/// Characters of the list of papers sent at most.
const MAX_LIBRARY_CHARS: usize = 4_000;

/// The papers, one line each, for the model to cite with real keys.
pub fn library_context(papers: &[crate::library::Paper]) -> String {
    let mut out = String::new();
    for p in papers.iter().filter(|p| !p.entry.key.is_empty()) {
        let plain = |f: &str| crate::bibtex::latex_to_plain(p.entry.get(f));
        let first_author = plain("author").split(" and ").next().unwrap_or("").trim().to_string();
        let line = format!("{}: {}, {}, {}\n", p.entry.key, first_author, plain("year"), clip(&crate::bibtex::latex_to_plain(&p.entry.display_title()), 100));
        if out.len() + line.len() > MAX_LIBRARY_CHARS {
            out.push_str("(and more)\n");
            break;
        }
        out.push_str(&line);
    }
    out.trim_end().to_string()
}

/// The errors of the last compile, if there were any.
pub fn errors_attachment(diagnostics: &[Diagnostic]) -> Option<Attachment> {
    let errors: Vec<&Diagnostic> = diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
    if errors.is_empty() {
        return None;
    }
    let text = errors
        .iter()
        .take(10)
        .map(|d| match (&d.file, d.line) {
            (Some(f), Some(l)) => format!("{f}:{l}: {}", d.message),
            (Some(f), None) => format!("{f}: {}", d.message),
            _ => d.message.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let label = match errors.len() {
        1 => "the error of the last compile".to_string(),
        n => format!("the {n} errors of the last compile"),
    };
    Some(Attachment { label, text: clip(&text, MAX_ATTACHED_CHARS) })
}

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

/// A part of a word-by-word comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Same,
    Removed,
    Added,
}

/// A code block that rewrites a passage the student sent: what it changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    /// The passage as it was sent (what "Replace" looks for in the editor).
    pub original: String,
    pub diff: Vec<(Change, String)>,
}

impl Proposal {
    /// The changes: ranges of `diff` with no unchanged part in them.
    pub fn hunks(&self) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for (i, (k, _)) in self.diff.iter().enumerate() {
            if *k == Change::Same {
                continue;
            }
            match out.last_mut() {
                Some(r) if r.end == i => r.end = i + 1,
                _ => out.push(i..i + 1),
            }
        }
        out
    }

    /// The passage with the changes kept (`keep[h]` for hunk `h`; missing
    /// ones are kept) and the others left as they were.
    pub fn apply(&self, keep: &[bool]) -> String {
        let hunks = self.hunks();
        let mut out = String::new();
        for (i, (k, t)) in self.diff.iter().enumerate() {
            let h = hunks.iter().position(|r| r.contains(&i));
            let kept = h.is_none_or(|h| keep.get(h).copied().unwrap_or(true));
            match k {
                Change::Same => out.push_str(t),
                Change::Added if kept => out.push_str(t),
                Change::Removed if !kept => out.push_str(t),
                _ => {}
            }
        }
        out
    }
}

/// Words, runs of spaces, and single other characters (so `\emph{x}` compares
/// as `\`, `emph`, `{`, `x`, `}`).
fn tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let class = |c: char| if c.is_alphanumeric() || c == '\'' || c == '’' { 1 } else if c.is_whitespace() { 2 } else { 3 };
    let mut prev: Option<u8> = None;
    for (i, c) in s.char_indices() {
        let k = class(c);
        if prev.is_some_and(|p| p != k || k == 3) {
            out.push(&s[start..i]);
            start = i;
        }
        prev = Some(k);
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Comparisons bigger than this (tokens × tokens, after the common start and
/// end) are shown as a whole replacement.
const MAX_DIFF_CELLS: usize = 2_000_000;

/// How `new` differs from `old`, word by word (the longest common subsequence
/// of their tokens); neighbouring parts of the same kind are merged.
pub fn word_diff(old: &str, new: &str) -> Vec<(Change, String)> {
    let (a, b) = (tokens(old), tokens(new));
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut parts: Vec<(Change, &str)> = a[..prefix].iter().map(|t| (Change::Same, *t)).collect();
    if ma.len() * mb.len() > MAX_DIFF_CELLS {
        parts.extend(ma.iter().map(|t| (Change::Removed, *t)));
        parts.extend(mb.iter().map(|t| (Change::Added, *t)));
    } else {
        // lcs[i][j]: common tokens of ma[i..] and mb[j..].
        let w = mb.len() + 1;
        let mut lcs = vec![0u32; (ma.len() + 1) * w];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                lcs[i * w + j] = if ma[i] == mb[j] { lcs[(i + 1) * w + j + 1] + 1 } else { lcs[(i + 1) * w + j].max(lcs[i * w + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() || j < mb.len() {
            if i < ma.len() && j < mb.len() && ma[i] == mb[j] {
                parts.push((Change::Same, ma[i]));
                i += 1;
                j += 1;
            } else if i < ma.len() && (j == mb.len() || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1]) {
                // What goes, before what comes in its place.
                parts.push((Change::Removed, ma[i]));
                i += 1;
            } else {
                parts.push((Change::Added, mb[j]));
                j += 1;
            }
        }
    }
    parts.extend(a[a.len() - suffix..].iter().map(|t| (Change::Same, *t)));
    // Neighbouring parts of the same kind are joined.
    let mut merged: Vec<(Change, String)> = Vec::new();
    for (k, t) in parts {
        match merged.last_mut() {
            Some((last, text)) if *last == k => text.push_str(t),
            _ => merged.push((k, t.to_string())),
        }
    }
    merged
}

/// The passage among `attachments` that `code` rewrites, compared word by
/// word; `None` when the code is something else (new LaTeX, an example) or
/// changes nothing. Cut passages (ending in "…") aren't compared.
pub fn proposal(attachments: &[Attachment], code: &str) -> Option<Proposal> {
    let words = |s: &str| tokens(s).iter().filter(|t| !t.trim().is_empty()).count();
    attachments
        .iter()
        .filter(|a| !a.text.ends_with('…') && !a.text.trim().is_empty() && a.text.trim() != code.trim())
        .filter_map(|a| {
            let original = a.text.trim_end_matches('\n');
            let diff = word_diff(original, code);
            let same: usize = diff.iter().filter(|(k, _)| *k == Change::Same).map(|(_, t)| words(t)).sum();
            // Mostly the same words: a rewrite of this passage.
            let score = same as f32 / words(original).max(words(code)).max(1) as f32;
            (score >= 0.5).then(|| (score, Proposal { original: original.to_string(), diff }))
        })
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str, attachments: Vec<Attachment>) -> Message {
        Message { role: Role::User, text: text.into(), attachments, model: None }
    }

    fn answer(text: &str) -> Message {
        Message { role: Role::Assistant, text: text.into(), attachments: Vec::new(), model: Some("m".into()) }
    }

    fn att(label: &str, text: &str) -> Attachment {
        Attachment { label: label.into(), text: text.into() }
    }

    #[test]
    fn request_sends_the_chat_with_its_attachments() {
        let chat = vec![user("Is this correct?", vec![att("intro.tex, line 3 (selected)", "Their are two.")])];
        let r = request("openrouter/free", &chat, "");
        assert_eq!(r["model"], "openrouter/free");
        let msgs = r["messages"].as_array().unwrap();
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(msgs[1]["role"], "user");
        assert_eq!(msgs[1]["content"], "Is this correct?\n\nintro.tex, line 3 (selected):\n<<<\nTheir are two.\n>>>");
    }

    #[test]
    fn old_attachments_are_only_named_and_long_chats_trimmed() {
        let mut chat = vec![user("q1", vec![att("a.tex, line 1 (selected)", "OLD")]), answer("a1")];
        chat.push(user("q2", vec![att("b.tex, line 2 (selected)", "MIDDLE")]));
        chat.push(answer("a2"));
        chat.push(user("q3", vec![att("c.tex, line 3 (selected)", "NEW")]));
        let body = request("m", &chat, "").to_string();
        assert!(!body.contains("OLD") && body.contains("Attached then: a.tex, line 1 (selected)."));
        assert!(body.contains("MIDDLE") && body.contains("NEW"), "the latest two are sent");

        let long: Vec<Message> = (0..40).map(|i| if i % 2 == 0 { user(&format!("q{i}"), vec![]) } else { answer(&format!("a{i}")) }).collect();
        let r = request("m", &long[..39], "");
        let msgs = r["messages"].as_array().unwrap();
        assert!(msgs.len() <= MAX_HISTORY + 1);
        assert_eq!(msgs[1]["role"], "user", "the history starts with a question");
        assert_eq!(msgs.last().unwrap()["content"], "q38");
    }

    #[test]
    fn attaches_the_selection_or_the_lines_around_the_cursor() {
        let text: String = (1..=40).map(|i| format!("line {i}\n")).collect();
        let sel_start = text.find("line 3\n").unwrap();
        let sel_end = text.find("line 5\n").unwrap() + "line 5".len();
        let a = text_attachment("intro.tex", &text, sel_start..sel_end).unwrap();
        assert_eq!(a.label, "intro.tex, lines 3–5 (selected)");
        assert_eq!(a.text, "line 3\nline 4\nline 5");

        let cursor = text.find("line 20\n").unwrap();
        let a = text_attachment("intro.tex", &text, cursor..cursor).unwrap();
        assert_eq!(a.label, "intro.tex, lines 10–30 (around the cursor, on line 20)");
        assert!(a.text.starts_with("line 10\n") && a.text.ends_with("line 30"));

        let a = text_attachment("x.tex", "only\n", 0..0).unwrap();
        assert_eq!(a.label, "x.tex, line 1 (around the cursor, on line 1)");
        assert!(text_attachment("x.tex", "\n  \n", 0..0).is_none(), "nothing to send");
        let big = "é".repeat(MAX_ATTACHED_CHARS);
        assert!(text_attachment("x.tex", &big, 0..big.len()).unwrap().text.ends_with('…'), "cut at a character");
    }

    #[test]
    fn whole_files_are_attached_up_to_a_limit() {
        assert!(file_attachment("a.tex", " \n ").is_none(), "empty file");
        let small = file_attachment("chapters/a.tex", "One.\nTwo.\n").unwrap();
        assert_eq!((small.label.as_str(), small.text.as_str()), ("chapters/a.tex (whole file)", "One.\nTwo.\n"));
        let big: String = "é".repeat(MAX_FILE_CHARS + 1234);
        let cut = file_attachment("b.tex", &big).unwrap();
        assert_eq!(cut.label, format!("b.tex (first 24,000 of {} characters)", "25,234"));
        assert_eq!(cut.text.chars().count(), MAX_FILE_CHARS + 1, "cut at a character, with …");
        assert!(cut.text.ends_with('…'));
    }

    #[test]
    fn added_passages_replace_the_automatic_one_and_are_used_once() {
        let text = "One.\nTwo.\nThree.\n";
        assert!(selection_attachment("a.tex", text, 3..3).is_none(), "nothing selected");
        let two = selection_attachment("a.tex", text, 5..9).unwrap();
        assert_eq!((two.label.as_str(), two.text.as_str()), ("a.tex, line 2", "Two."));
        let both = selection_attachment("a.tex", text, 0..9).unwrap();
        assert_eq!(both.label, "a.tex, lines 1–2");

        let mut ai = Assistant::default();
        let auto = || Some(att("a.tex, line 1 (selected)", "One."));
        let errors = || Some(att("the error of the last compile", "x"));
        assert_eq!(ai.take_attachments(auto(), errors()), vec![auto().unwrap(), errors().unwrap()], "nothing added: the automatic one");
        assert!(ai.pin(two.clone()) && ai.pin(both.clone()));
        assert!(!ai.pin(two.clone()), "the same passage only once");
        assert_eq!(ai.take_attachments(auto(), None), vec![two, both], "only what was added");
        assert!(ai.pinned.is_empty(), "used up");
        ai.attach_text = false;
        assert!(ai.take_attachments(auto(), None).is_empty());
    }

    #[test]
    fn attaches_compile_errors_only() {
        let d = |severity, file: Option<&str>, line, message: &str| Diagnostic { severity, file: file.map(Into::into), line, message: message.into() };
        assert!(errors_attachment(&[d(Severity::Warning, None, None, "Overfull \\hbox")]).is_none());
        let a = errors_attachment(&[d(Severity::Error, Some("./ch/intro.tex"), Some(4), "Undefined control sequence."), d(Severity::Warning, None, None, "w")]).unwrap();
        assert_eq!(a.label, "the error of the last compile");
        assert_eq!(a.text, "./ch/intro.tex:4: Undefined control sequence.");
    }

    #[test]
    fn rewrites_are_compared_word_by_word() {
        use Change::*;
        assert_eq!(
            word_diff("Their are two result.", "There are two results."),
            vec![(Removed, "Their".into()), (Added, "There".into()), (Same, " are two ".into()), (Removed, "result".into()), (Added, "results".into()), (Same, ".".into())]
        );
        assert_eq!(word_diff("same", "same"), vec![(Same, "same".into())]);
        assert_eq!(word_diff("", "new"), vec![(Added, "new".into())]);
        assert_eq!(word_diff("\\emph{a}", "\\textbf{a}"), vec![(Same, "\\".into()), (Removed, "emph".into()), (Added, "textbf".into()), (Same, "{a}".into())]);

        let sent = [att("the error of the last compile", "Undefined control sequence."), att("a.tex, line 2 (selected)", "Their are two results.\n")];
        let p = proposal(&sent, "There are two results.").unwrap();
        assert_eq!(p.original, "Their are two results.", "compared with the passage it rewrites");
        assert!(p.diff.contains(&(Added, "There".into())));
        assert!(proposal(&sent, "\\begin{figure}\n\\centering\n\\end{figure}").is_none(), "new code isn't a rewrite");
        assert!(proposal(&sent, "Their are two results.").is_none(), "nothing changed");
        assert!(proposal(&[att("a.tex (first 24,000 of 30,000 characters)", "Their are two results…")], "There are two results.").is_none(), "cut passages aren't compared");
    }

    #[test]
    fn each_change_can_be_kept_or_left_out() {
        let p = proposal(&[att("a.tex, line 1 (selected)", "Their are two result.")], "There are two results.").unwrap();
        assert_eq!(p.hunks().len(), 2);
        assert_eq!(p.apply(&[]), "There are two results.", "all kept");
        assert_eq!(p.apply(&[true, false]), "There are two result.");
        assert_eq!(p.apply(&[false, false]), "Their are two result.");
    }

    #[test]
    fn quick_actions_lines_and_papers() {
        assert!(QuickAction::Grammar.question().contains("one code block"));
        assert_eq!(QuickAction::Translate("French").label(), "Translate into French");
        let text = "a\nb\nc\nd\n";
        let a = lines_attachment("x.tex", text, 2, 3, "around the error").unwrap();
        assert_eq!((a.label.as_str(), a.text.as_str()), ("x.tex, lines 2–3 (around the error)", "b\nc"));
        assert_eq!(lines_attachment("x.tex", text, 0, 99, "e").unwrap().text, "a\nb\nc\nd", "clamped to the file");

        let mut entry = crate::bibtex::BibEntry { key: "vaswani2017".into(), ..Default::default() };
        entry.set("title", "Attention Is All You Need");
        entry.set("author", "Vaswani, Ashish and Shazeer, Noam");
        entry.set("year", "2017");
        let mut lib = crate::library::Library::default();
        let id = lib.add(entry);
        let mut paper = lib.get(id).unwrap().clone();
        paper.notes = "Key paper for chapter 2.".into();
        let a = paper_attachment(&paper, None);
        assert!(a.label.starts_with("paper vaswani2017"));
        assert!(a.text.contains("Citation key: vaswani2017") && a.text.contains("notes: Key paper"));
        assert_eq!(library_context(std::slice::from_ref(&paper)), "vaswani2017: Vaswani, Ashish, 2017, Attention Is All You Need");
        let r = request("m", &[user("Which paper?", vec![])], &library_context(&[paper]));
        assert!(r["messages"][0]["content"].as_str().unwrap().ends_with("vaswani2017: Vaswani, Ashish, 2017, Attention Is All You Need"));
    }

    #[test]
    fn request_size_is_estimated() {
        let small = request_tokens(&[], "", "Hi", &[]);
        let big = request_tokens(&[], "", "Hi", &[att("a.tex (whole file)", &"word ".repeat(8000))]);
        assert!(small < 500 && big > 10_000 && big < 11_000, "{small} {big}");
        assert_eq!(attachment_tokens(&att("x", "abcdefg")), 2);
        assert_eq!((short_count(950), short_count(3200), short_count(12000)), ("950".into(), "3.2k".into(), "12k".into()));
    }

    #[test]
    fn chats_are_kept_and_reopened() {
        let mut ai = Assistant { messages: vec![user("First question\nmore", vec![]), answer("a")], ..Default::default() };
        ai.new_chat();
        assert!(ai.messages.is_empty() && ai.chats_changed);
        assert_eq!(ai.past[0].title, "First question");
        ai.messages = vec![user("Second", vec![])];
        ai.open_past(0);
        assert_eq!(ai.messages[0].text, "First question\nmore");
        assert_eq!(ai.past.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), vec!["Second"], "the current one is put aside");
        ai.new_chat();
        ai.new_chat();
        assert_eq!(ai.past.len(), 2, "an empty chat isn't kept");
        let json = serde_json::to_string(&ai.file()).unwrap();
        let back: ChatFile = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ai.file());
        let old: ChatFile = serde_json::from_str("{}").unwrap();
        assert!(old.current.is_empty());
    }

    #[test]
    fn stopping_keeps_what_has_arrived() {
        fn slow(_: &crate::ai::Access, _: &Value, on_text: &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String> {
            on_text("<think>hmm</think>Half an ");
            on_text("answer");
            while on_text("") {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err("Stopped.".into())
        }
        let ctx = egui::Context::default();
        let mut ai = Assistant { ask: slow, ..Default::default() };
        let access = crate::ai::Access { provider: crate::ai::Provider::OpenRouter, key: "sk-or-v1-x".into(), from_env: false };
        ai.send(&ctx, access, "m", "Hi", Vec::new());
        let start = std::time::Instant::now();
        while ai.streamed() != "Half an answer" && start.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(ai.streamed(), "Half an answer", "shown as it comes, without the thinking");
        ai.cancel();
        assert!(!ai.busy());
        assert_eq!(ai.messages.last().map(|m| (m.text.as_str(), m.model.as_deref())), Some(("Half an answer", Some("m, stopped"))));
    }

    #[test]
    fn answers_split_into_prose_and_code() {
        let ans = "## Fix\nUse **booktabs**:\n\n\n```latex\n\\toprule\n  a & b \\\\\n```\nThen:\n- one\n  * two\n```\nunfinished";
        assert_eq!(
            pieces(ans),
            vec![
                Piece::Text("Fix\nUse booktabs:".into()),
                Piece::Code("\\toprule\n  a & b \\\\".into()),
                Piece::Text("Then:\n• one\n  • two".into()),
                Piece::Code("unfinished".into()),
            ]
        );
        assert_eq!(pieces("Just text."), vec![Piece::Text("Just text.".into())]);
    }
}
