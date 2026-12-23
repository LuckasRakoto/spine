//! Reading the text of the library's PDFs on background threads, and the
//! file it is kept in.

use super::{PaperText, Stamp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// Raise it when the text read from the same PDF changes.
const VERSION: u32 = 1;

type Texts = HashMap<String, Arc<PaperText>>;

#[derive(Deserialize)]
struct Cache {
    version: u32,
    papers: HashMap<String, PaperText>,
}

#[derive(Serialize)]
struct CacheRef<'a> {
    version: u32,
    papers: BTreeMap<&'a str, &'a PaperText>,
}

/// Missing, unreadable or of another version: the PDFs are read again.
pub(super) fn load(file: &Path) -> Texts {
    let cache = std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str::<Cache>(&s).ok()).filter(|c| c.version == VERSION);
    cache.map(|c| c.papers.into_iter().map(|(k, v)| (k, Arc::new(v))).collect()).unwrap_or_default()
}

fn save(file: &Path, texts: &Texts) {
    let papers = texts.iter().filter(|(_, t)| t.stamp.is_some()).map(|(k, t)| (k.as_str(), &**t)).collect();
    let result = serde_json::to_vec(&CacheRef { version: VERSION, papers }).map_err(|e| e.to_string());
    if let Err(e) = result.and_then(|json| crate::fsutil::write_atomic(file, &json).map_err(|e| e.to_string())) {
        log::warn!("could not keep the papers' text in {}: {e}", file.display());
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64;
    Some(Stamp { bytes: meta.len(), modified })
}

/// Reads one PDF. One that can't be read has no pages.
fn read(path: &Path, stamp: Option<Stamp>) -> PaperText {
    // A broken PDF mustn't stop the others from being read.
    let pages = std::panic::catch_unwind(|| crate::pdfview::page_texts(path)).unwrap_or_else(|_| Err("the PDF reader crashed".into()));
    let pages = pages.unwrap_or_else(|e| {
        log::warn!("could not read the text of {}: {e}", path.display());
        Vec::new()
    });
    PaperText { stamp, pages }
}

/// Sends the text of each of `pdfs`: `known` or kept from last time when the
/// file didn't change, read again otherwise. Stops when the receiver is
/// dropped; it disconnects when all are done.
pub(super) fn start(ctx: &egui::Context, root: &Path, cache: &Path, pdfs: &[String], known: Texts) -> Receiver<(String, Arc<PaperText>)> {
    let (tx, rx) = channel();
    let job = Job { ctx: ctx.clone(), root: root.to_path_buf(), cache: cache.to_path_buf(), pdfs: pdfs.to_vec(), tx };
    std::thread::spawn(move || job.run(known));
    rx
}

struct Job {
    ctx: egui::Context,
    root: PathBuf,
    cache: PathBuf,
    pdfs: Vec<String>,
    tx: Sender<(String, Arc<PaperText>)>,
}

impl Job {
    /// Returns false when nobody wants the texts any more.
    fn send(&self, pdf: &str, text: &Arc<PaperText>) -> bool {
        let sent = self.tx.send((pdf.to_string(), text.clone())).is_ok();
        self.ctx.request_repaint();
        sent
    }

    fn run(self, known: Texts) {
        let kept = load(&self.cache);
        let (mut texts, mut changed) = (Texts::new(), Vec::new());
        for pdf in &self.pdfs {
            let now = stamp(&self.root.join(pdf));
            match [known.get(pdf), kept.get(pdf)].into_iter().flatten().find(|t| now.is_some() && t.stamp == now) {
                Some(text) => {
                    if !self.send(pdf, text) {
                        return;
                    }
                    texts.insert(pdf.clone(), text.clone());
                }
                None => changed.push((pdf, now)),
            }
        }
        // Half of the processors, to leave the window its own.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 4).min(changed.len());
        let next = AtomicUsize::new(0);
        let wanted = AtomicBool::new(true);
        let done = Mutex::new(&mut texts);
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    while wanted.load(Ordering::Relaxed)
                        && let Some((pdf, now)) = changed.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let text = Arc::new(read(&self.root.join(pdf), now.clone()));
                        if !self.send(pdf, &text) {
                            wanted.store(false, Ordering::Relaxed);
                        }
                        done.lock().unwrap_or_else(|e| e.into_inner()).insert((*pdf).clone(), text);
                    }
                });
            }
        });
        if !wanted.into_inner() {
            return;
        }
        log::debug!("papers' text: {} read, {} kept", changed.len(), self.pdfs.len() - changed.len());
        // Also when a paper left the library: its text goes too.
        if !changed.is_empty() || kept.len() != texts.len() {
            save(&self.cache, &texts);
        }
        // The last repaint may have come before the channel closed.
        let ctx = self.ctx.clone();
        drop(self);
        ctx.request_repaint();
    }
}
