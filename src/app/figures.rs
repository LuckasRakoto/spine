//! Pasting or dropping images: copy them into the project and write the
//! figure at the cursor.

use super::*;
use crate::editor::PastedImages;
use crate::figures;

impl WsState {
    pub fn paste_images(&mut self, pasted: &PastedImages) {
        let root = self.ws.root.clone();
        match pasted {
            PastedImages::Files(files) => self.add_image_files(files),
            PastedImages::Pixels(image) => self.add_figures(|| vec![figures::save_pasted(&root, image)]),
        }
    }

    pub(super) fn add_image_files(&mut self, files: &[PathBuf]) {
        if self.view != View::Write {
            self.toasts.info("To add an image as a figure, open the .tex file it goes in, then drop it there.");
            return;
        }
        let root = self.ws.root.clone();
        self.add_figures(|| files.iter().map(|f| figures::import(&root, f)).collect());
    }

    /// Insert the pictures `save` puts in the project. It runs only when
    /// there is a place for them, so no stray files are left behind.
    fn add_figures(&mut self, save: impl FnOnce() -> Vec<Result<String, String>>) {
        let spot = match self.editor.figure_spot() {
            Ok(spot) => spot,
            Err(why) => return self.toasts.info(why),
        };
        let mut rels = Vec::new();
        for saved in save() {
            match saved {
                Ok(rel) => rels.push(rel),
                Err(e) => self.toasts.error(e),
            }
        }
        if rels.is_empty() {
            return;
        }
        // The scan may be a moment old: labels just typed are in the text.
        let text = self.editor.active_doc().map(|d| d.text.clone()).unwrap_or_default();
        let taken = |l: &str| self.scan.labels.iter().any(|(x, ..)| x == l) || text.contains(&format!("\\label{{{l}}}"));
        let body = figures::snippet_body(&rels, spot.in_figure, &taken);
        self.editor.insert_figure(spot, &body);
        self.request_scan();
        let what = if rels.len() == 1 { rels[0].clone() } else { format!("{} images", rels.len()) };
        // These load graphicx themselves.
        let loaded = ["graphicx", "tikz", "pgfplots"].iter().any(|p| self.scan.packages.iter().any(|x| x == p));
        let hint = if loaded { "" } else { ". It needs \\usepackage{graphicx} in the preamble" };
        self.toasts.info(format!("Added {what} as a figure{hint}"));
    }
}
