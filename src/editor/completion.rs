//! Completion: what the cursor is in (a citation, a reference, an environment,
//! a package, a command or a snippet trigger), the suggestions for it, and the
//! popup that offers them.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Cite,
    Ref,
    Environment,
    /// `\usepackage{…`
    Package,
}

/// If the cursor is inside `\cite{…`, `\ref{…` or `\begin{…`, return the kind,
/// the byte where the current key starts and the typed prefix.
pub fn completion_context(text: &str, cursor: usize) -> Option<(CompletionKind, usize, String)> {
    let cursor = cursor.min(text.len());
    let line_start = text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let before = &text[line_start..cursor];
    let brace = before.rfind('{')?;
    let inside = &before[brace + 1..];
    if inside.contains('}') {
        return None;
    }
    // Walk back over optional [..] arguments and a star to the command name.
    let mut head = before[..brace].trim_end();
    while head.ends_with(']') {
        let open = head.rfind('[')?;
        head = head[..open].trim_end();
    }
    head = head.strip_suffix('*').unwrap_or(head);
    let name_start = head.rfind('\\')?;
    let name = &head[name_start + 1..];
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let kind = if name == "usepackage" || name == "RequirePackage" {
        CompletionKind::Package
    } else if lower.contains("cite") {
        CompletionKind::Cite
    } else if lower.ends_with("ref") {
        CompletionKind::Ref
    } else if name == "begin" || name == "end" {
        CompletionKind::Environment
    } else {
        return None;
    };
    let key_start_in_inside = if matches!(kind, CompletionKind::Cite | CompletionKind::Package) { inside.rfind(',').map(|i| i + 1).unwrap_or(0) } else { 0 };
    let raw = &inside[key_start_in_inside..];
    let trimmed = raw.trim_start();
    let start = line_start + brace + 1 + key_start_in_inside + (raw.len() - trimmed.len());
    Some((kind, start, trimmed.to_string()))
}

/// Replace the typed `prefix` (starting at byte `start`) with `key`, closing
/// the brace if needed; `\begin{env}` also gets a matching `\end{env}`.
/// Returns the new text and the cursor position.
pub fn apply_completion(text: &str, kind: CompletionKind, start: usize, prefix: &str, key: &str) -> (String, usize) {
    let end = (start + prefix.len()).min(text.len());
    let next = text[end..].chars().next();
    let mut insert = key.to_string();
    let close = next != Some('}') && next != Some(',');
    if close {
        insert.push('}');
    }
    let mut out = String::with_capacity(text.len() + insert.len() + 16);
    out.push_str(&text[..start]);
    out.push_str(&insert);
    let mut cursor = start + insert.len();
    if kind == CompletionKind::Environment && text[..start].ends_with("\\begin{") && close {
        let line_start = text[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let indent: String = text[line_start..start].chars().take_while(|c| c.is_whitespace()).collect();
        out.push_str(&format!("\n{indent}  \n{indent}\\end{{{key}}}"));
        cursor += 1 + indent.len() + 2;
    }
    out.push_str(&text[end..]);
    (out, cursor)
}

/// A command being typed: `\fr` right before the cursor (not inside a word,
/// not escaped as in `\\fr`, not in a comment). Returns the byte of its
/// backslash and what was typed, backslash included.
pub fn command_context(text: &str, cursor: usize) -> Option<(usize, String)> {
    let cursor = cursor.min(text.len());
    if text[cursor..].chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let before = &text[..cursor];
    let letters = before.bytes().rev().take_while(|b| b.is_ascii_alphabetic()).count();
    let start = cursor - letters;
    if letters == 0 || !before[..start].ends_with('\\') {
        return None;
    }
    // An even run of backslashes is `\\` (a line break) and then letters.
    let slashes = before[..start].bytes().rev().take_while(|&b| b == b'\\').count();
    if slashes % 2 == 0 {
        return None;
    }
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line = &before[line_start..];
    if crate::texscan::strip_comment(line).len() < line.len() {
        return None;
    }
    Some((start - 1, before[start - 1..].to_string()))
}

/// Commands starting with `typed` (`\fr`), as (signature, detail), those
/// that match its case first. None when `typed` is already a whole command
/// name, so Enter after `\alpha` is just a new line.
pub fn command_candidates<'a>(commands: &'a [crate::packages::Command], typed: &str, limit: usize) -> Vec<&'a crate::packages::Command> {
    if commands.iter().any(|c| c.name == typed) {
        return Vec::new();
    }
    let lower = typed.to_lowercase();
    let mut exact: Vec<&crate::packages::Command> = Vec::new();
    let mut other: Vec<&crate::packages::Command> = Vec::new();
    for c in commands {
        if c.name.starts_with(typed) {
            exact.push(c);
        } else if c.name.to_lowercase().starts_with(&lower) {
            other.push(c);
        }
    }
    exact.sort_by_key(|c| c.name.len());
    exact.extend(other);
    exact.truncate(limit);
    exact
}

pub const COMMON_ENVIRONMENTS: &[&str] = &[
    "figure", "table", "equation", "equation*", "align", "align*", "itemize", "enumerate", "description", "tabular",
    "center", "abstract", "quote", "verbatim", "minipage", "theorem", "lemma", "proof", "definition", "subfigure",
];

/// Filter completion candidates: prefix matches first, then substring matches.
pub fn filter_candidates<'a>(items: &'a [(String, String)], prefix: &str, limit: usize) -> Vec<&'a (String, String)> {
    let p = prefix.to_lowercase();
    let mut starts: Vec<&(String, String)> = Vec::new();
    let mut contains: Vec<&(String, String)> = Vec::new();
    for it in items {
        let k = it.0.to_lowercase();
        if k.starts_with(&p) {
            starts.push(it);
        } else if k.contains(&p) || it.1.to_lowercase().contains(&p) {
            contains.push(it);
        }
    }
    starts.extend(contains);
    starts.truncate(limit);
    starts
}

/// What the cursor is in this frame and the suggestions for it.
pub(super) struct Suggestions {
    /// A citation key, label, environment or package being typed.
    ctx_info: Option<(CompletionKind, usize, String)>,
    /// Otherwise, a command being typed (`\fr` → `\frac{}{}`).
    cmd_ctx: Option<(usize, String)>,
    /// Otherwise, a snippet trigger before the cursor (at a word's end).
    snippet_ctx: Option<(usize, String)>,
    /// What the popup offers: the text to insert and a description.
    pub(super) list: Vec<(String, String)>,
}

impl Document {
    /// Put the caret at the end of `word` and give the editor the keyboard,
    /// without suggestions for that word popping up.
    pub fn caret_after(&mut self, word: Range<usize>) {
        self.pending_select = Some(word.end..word.end);
        self.completion_dismissed_at = Some(word.start);
    }
}

impl Suggestions {
    /// The suggestions at the document's cursor (from last frame's cursor).
    pub(super) fn find(doc: &Document, latex: bool, snippets: &[crate::snippets::Snippet], completions: &Completions, env_items: &[(String, String)]) -> Self {
        let ctx_info = if latex { completion_context(&doc.text, doc.cursor) } else { None };
        let cmd_ctx = if latex && ctx_info.is_none() { command_context(&doc.text, doc.cursor) } else { None };
        let snippet_ctx = if ctx_info.is_none() && !snippets.is_empty() {
            crate::snippets::trigger_before(&doc.text, doc.cursor)
                .filter(|_| !doc.text[doc.cursor.min(doc.text.len())..].chars().next().is_some_and(|c| c.is_alphanumeric()))
                .map(|(start, w)| (start, w.to_string()))
        } else {
            None
        };
        let mut candidates: Vec<(String, String)> = match &ctx_info {
            Some((kind, start, prefix)) if doc.completion_dismissed_at != Some(*start) => {
                let items: &[(String, String)] = match kind {
                    CompletionKind::Cite => &completions.cite,
                    CompletionKind::Ref => &completions.labels,
                    CompletionKind::Environment if !completions.environments.is_empty() => &completions.environments,
                    CompletionKind::Environment => env_items,
                    CompletionKind::Package => &completions.packages,
                };
                filter_candidates(items, prefix, 8).into_iter().cloned().collect()
            }
            _ => Vec::new(),
        };
        if let Some((start, word)) = &snippet_ctx
            && doc.completion_dismissed_at != Some(*start)
            && (word.chars().count() >= 2 || snippets.iter().any(|s| s.trigger == *word))
        {
            let mut seen = std::collections::HashSet::new();
            let mut list: Vec<(String, String)> = snippets
                .iter()
                .filter(|s| !s.trigger.is_empty() && s.trigger.starts_with(word.as_str()) && seen.insert(s.trigger.clone()))
                .map(|s| (s.trigger.clone(), if s.description.is_empty() { "snippet".to_string() } else { format!("snippet · {}", s.description) }))
                .collect();
            list.sort_by_key(|(t, _)| (t != word, t.len()));
            list.truncate(8);
            candidates = list;
        }
        // Commands come after the snippets that match.
        if let Some((start, typed)) = &cmd_ctx
            && doc.completion_dismissed_at != Some(*start)
            && candidates.len() < 8
        {
            let room = 8 - candidates.len();
            let more: Vec<(String, String)> = command_candidates(&completions.commands, typed, room)
                .into_iter()
                .filter(|c| !candidates.iter().any(|(k, _)| *k == c.signature))
                .map(|c| (c.signature.clone(), c.detail.clone()))
                .collect();
            candidates.extend(more);
        }
        Suggestions { ctx_info, cmd_ctx, snippet_ctx, list: candidates }
    }

    /// The popup's keys: Up/Down choose, Tab/Enter take the highlighted
    /// suggestion (returned), Esc dismisses the popup at this place.
    pub(super) fn popup_keys(&self, ui: &egui::Ui, doc: &mut Document) -> Option<String> {
        let mut accept = None;
        let n = self.list.len();
        doc.completion_index = doc.completion_index.min(n - 1);
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                doc.completion_index = (doc.completion_index + 1) % n;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                doc.completion_index = (doc.completion_index + n - 1) % n;
            }
            // Tab or Enter takes the highlighted suggestion (snippets
            // too); Shift+Enter is a plain new line (consume_key ignores
            // Shift, hence the explicit check), and so is Enter after Esc.
            // Shift+Tab is left to outdent.
            let plain = |i: &egui::InputState, k| i.modifiers.is_none() && i.key_pressed(k);
            let (tab, enter) = (plain(i, Key::Tab), plain(i, Key::Enter));
            if (tab && i.consume_key(Modifiers::NONE, Key::Tab)) || (enter && i.consume_key(Modifiers::NONE, Key::Enter)) {
                accept = Some(self.list[doc.completion_index].0.clone());
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                doc.completion_dismissed_at =
                    self.ctx_info.as_ref().map(|c| c.1).or(self.snippet_ctx.as_ref().map(|c| c.0)).or(self.cmd_ctx.as_ref().map(|c| c.0));
            }
        });
        accept
    }

    /// Draw the popup under the cursor; returns the suggestion clicked.
    pub(super) fn popup(&self, ui: &egui::Ui, id: egui::Id, doc: &Document, out: &egui::text_edit::TextEditOutput) -> Option<String> {
        let mut accept = None;
        let ccursor = CCursor::new(byte_to_char(&doc.text, doc.cursor));
        let r = out.galley.pos_from_cursor(ccursor).translate(out.galley_pos.to_vec2());
        let selected = doc.completion_index;
        egui::Area::new(id.with("completion"))
            .fixed_pos(r.left_bottom() + egui::vec2(0.0, 2.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(460.0);
                    for (i, (key, detail)) in self.list.iter().enumerate() {
                        let text = if detail.is_empty() { key.clone() } else { format!("{key}  —  {detail}") };
                        let text: String = text.chars().take(90).collect();
                        if ui.selectable_label(i == selected, egui::RichText::new(text).monospace()).clicked() {
                            accept = Some(key.clone());
                        }
                    }
                    ui.weak("Up/Down choose · Tab/Enter insert · Shift+Enter new line · Esc dismiss");
                });
            });
        accept
    }

    /// Put the chosen suggestion `key` in the text: a snippet, a command
    /// (with its tab stops) or a key, label, environment or package.
    pub(super) fn accept(self, doc: &mut Document, key: &str, snippets: &[crate::snippets::Snippet], completions: &Completions, resp: &mut EditorResponse) {
        if let Some((start, word)) = &self.snippet_ctx
            && let Some(sn) = snippets.iter().find(|s| s.trigger == key)
        {
            let end = (*start + word.len()).min(doc.text.len());
            insert_snippet_at(doc, *start..end, sn, resp);
        } else if let Some((start, typed)) = &self.cmd_ctx
            && let Some(cmd) = completions.commands.iter().find(|c| c.signature == key)
        {
            let end = (*start + typed.len()).min(doc.text.len());
            let sn = crate::snippets::Snippet { trigger: String::new(), description: String::new(), body: cmd.body.clone() };
            insert_snippet_at(doc, *start..end, &sn, resp);
        } else if let Some((kind, start, prefix)) = self.ctx_info {
            let (text, cursor) = apply_completion(&doc.text, kind, start, &prefix, key);
            doc.text = text;
            doc.pending_select = Some(cursor..cursor);
            doc.dirty = true;
            doc.last_edit = Some(Instant::now());
            resp.changed = true;
        }
    }
}

/// Replace `range` with a snippet and start filling in its stops.
fn insert_snippet_at(doc: &mut Document, range: Range<usize>, sn: &crate::snippets::Snippet, resp: &mut EditorResponse) {
    let (text, sel, session) = crate::snippets::insert(&doc.text, range, sn);
    doc.text = text;
    doc.cursor = sel.end;
    doc.pending_select = Some(sel);
    doc.dirty = true;
    doc.last_edit = Some(Instant::now());
    resp.changed = true;
    track(doc, Instant::now());
    doc.snippet = session;
}

/// Tab / Shift+Tab move between a snippet's stops; Esc (outside vim) ends it.
pub(super) fn snippet_tab_keys(ui: &egui::Ui, doc: &mut Document, esc_ends: bool) {
    // Shift+Tab first: consume_key(NONE, Tab) also takes Shift+Tab.
    let (prev, next, esc) = ui.input_mut(|i| {
        (i.consume_key(Modifiers::SHIFT, Key::Tab), i.consume_key(Modifiers::NONE, Key::Tab), esc_ends && i.consume_key(Modifiers::NONE, Key::Escape))
    });
    if let Some(sn) = &mut doc.snippet {
        if esc {
            doc.snippet = None;
        } else if next || prev {
            if next {
                sn.current += 1;
            } else {
                sn.current = sn.current.saturating_sub(1);
            }
            let r = sn.stops[sn.current.min(sn.stops.len() - 1)].clone();
            doc.pending_select = Some(r.clone());
            doc.cursor = r.end;
            if sn.current + 1 >= sn.stops.len() {
                doc.snippet = None; // reached $0
            }
        }
    }
}
