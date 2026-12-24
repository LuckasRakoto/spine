//! The background thread that opens the PDF and renders its pages.

use super::*;

pub(super) enum Cmd {
    Load { generation: u64, path: PathBuf },
    Render { generation: u64, page: usize, scale: f32 },
    /// Find what to highlight at the target of a link.
    Locate { generation: u64, place: links::Place },
    /// Drop queued renders outside this page range.
    Retain { generation: u64, first: usize, last: usize },
}

pub(super) enum Msg {
    Loaded { generation: u64, sizes: Vec<Vec2> },
    Links { generation: u64, pages: Vec<Vec<links::Link>> },
    Comments { generation: u64, comments: Vec<comments::Comment> },
    Located { generation: u64, page: usize, rect: Rect },
    Failed { generation: u64, error: String },
    Rendered { generation: u64, page: usize, scale: f32, image: ColorImage },
}

pub(super) fn spawn_worker(ctx: egui::Context) -> (Sender<Cmd>, Receiver<Msg>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let (msg_tx, msg_rx) = mpsc::channel::<Msg>();
    std::thread::Builder::new()
        .name("pdf-render".into())
        .spawn(move || worker_loop(cmd_rx, msg_tx, ctx))
        .expect("spawn pdf render thread");
    (cmd_tx, msg_rx)
}

pub(super) fn worker_loop(rx: Receiver<Cmd>, tx: Sender<Msg>, ctx: egui::Context) {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings};

    let mut next_load: Option<(u64, PathBuf)> = None;
    loop {
        let (generation, path) = match next_load.take() {
            Some(l) => l,
            None => match rx.recv() {
                Ok(Cmd::Load { generation, path }) => (generation, path),
                Ok(_) => continue,
                Err(_) => return,
            },
        };
        let send = |m: Msg| {
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        let data = match std::fs::read(&path) {
            Ok(d) => d,
            Err(e) => {
                log::warn!("could not read {}: {e}", path.display());
                send(Msg::Failed { generation, error: format!("{}: {e}", path.display()) });
                continue;
            }
        };
        let bytes = data.len();
        let pdf = match Pdf::new(data) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("could not parse the PDF {}: {e:?}", path.display());
                send(Msg::Failed { generation, error: format!("Could not read PDF: {e:?}") });
                continue;
            }
        };
        let sizes: Vec<Vec2> = pdf.pages().iter().map(|p| {
            let (w, h) = p.render_dimensions();
            vec2(w, h)
        }).collect();
        log::debug!("PDF loaded: {} ({} pages, {bytes} bytes)", path.display(), sizes.len());
        send(Msg::Loaded { generation, sizes });
        let links::Links { pages, sources } = links::read_links(&pdf);
        log::debug!("read {} links", pages.iter().map(Vec::len).sum::<usize>());
        send(Msg::Links { generation, pages });
        send(Msg::Comments { generation, comments: comments::read_comments(&pdf) });

        let cache = RenderCache::new();
        let interp = InterpreterSettings::default();
        let render_settings = RenderSettings::default();
        let text_cache = hayro::hayro_interpret::InterpreterCache::new();
        let mut queue: Vec<(usize, f32)> = Vec::new();
        'doc: loop {
            let mut handle = |cmd: Cmd, queue: &mut Vec<(usize, f32)>| -> bool {
                match cmd {
                    Cmd::Load { generation, path } => {
                        next_load = Some((generation, path));
                        return false;
                    }
                    Cmd::Render { generation: g, page, scale } if g == generation => {
                        queue.retain(|(p, _)| *p != page);
                        queue.push((page, scale));
                    }
                    Cmd::Locate { generation: g, place } if g == generation => {
                        if let Some(page) = pdf.pages().get(place.page)
                            && let Some(rect) = entry::entry_at(&find::read_page(page, &text_cache), &place, &sources)
                        {
                            send(Msg::Located { generation, page: place.page, rect });
                        }
                    }
                    Cmd::Retain { generation: g, first, last } if g == generation => {
                        queue.retain(|(p, _)| *p + 1 >= first && *p <= last + 1);
                    }
                    _ => {}
                }
                true
            };
            if queue.is_empty() {
                match rx.recv() {
                    Ok(cmd) => {
                        if !handle(cmd, &mut queue) {
                            break 'doc;
                        }
                    }
                    Err(_) => return,
                }
            }
            while let Ok(cmd) = rx.try_recv() {
                if !handle(cmd, &mut queue) {
                    break 'doc;
                }
            }
            // Most recent request first: it is what the user is looking at.
            let Some((page_idx, scale)) = queue.pop() else { continue };
            let pages = pdf.pages();
            let Some(page) = pages.get(page_idx) else { continue };
            let pixmap = hayro::render(
                page,
                &cache,
                &interp,
                &render_settings,
                &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
            );
            let size = [pixmap.width() as usize, pixmap.height() as usize];
            if size[0] == 0 || size[1] == 0 {
                log::warn!("page {} of {} rendered empty at scale {scale}", page_idx + 1, path.display());
                continue;
            }
            let image = ColorImage::from_rgba_premultiplied(size, pixmap.data_as_u8_slice());
            send(Msg::Rendered { generation, page: page_idx, scale, image });
        }
    }
}
