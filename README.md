# Thesis Studio

A fast, offline desktop app for writing and organising a LaTeX thesis, written
in Rust ([egui](https://github.com/emilk/egui)). It needs no internet connection
and no services: everything lives in your thesis folder.

- **LaTeX editor**: syntax highlighting, tabs, line numbers, find & replace,
  `⌘/` comment toggling, autosave, and completion for `\cite{…}` (from your
  library), `\ref{…}` (from your labels) and `\begin{…}`.
- **Compiler**: uses your local TeX (latexmk → pdflatex/xelatex/lualatex +
  BibTeX/Biber, or Tectonic). Errors and warnings link to the file and line.
- **PDF preview** next to the editor, with SyncTeX: `⌘J` jumps from the cursor
  to the PDF, `⌘`-click in the PDF jumps to the source.
- **Paper library**: add papers through a form that follows the BibTeX entry
  type (or paste BibTeX), import `.bib` files, attach PDFs. `references.bib` is
  generated automatically.
- **Paper reader**: read attached PDFs in the app with a highlighter, pen,
  post-it notes and an eraser. Annotations are saved in the library and never
  change the PDF file.
- **Paper overview**: summary/notes, ideas for the thesis, tags, rating,
  reading status, date added / last opened / times opened, reading progress,
  the list of annotations, and every place the paper is cited in the thesis.
- **Thesis overview**: outline, TODO list (`% TODO …` and `\todo{…}`), word
  count, and citations missing from the library.
- **Source control** (git, VS Code style): commit with a message, stage or
  discard single files, see coloured diffs of changes and of any past commit,
  revert a commit or roll back to one, and push/pull to a remote (GitHub, a
  server, or a bare repository on a USB stick). Rolling back keeps the
  previous state on a `backup/before-rollback-…` branch and stashes
  uncommitted work, so nothing is lost. Uses the system `git`, or a portable
  one in a `git/` folder next to the app.
- **Whiteboards**: sticky notes, text, shapes, arrows, free drawing and cards
  for library papers, with undo/redo, zoom and pan. A board can be started
  from the thesis outline. Saved in `.thesis/whiteboards.json`.
- **Light, dark or system theme**, a single icon sidebar with tooltips, and a
  **guided tour** on first launch (replay it from Settings > Help).

## Running

```sh
cargo run --release                 # opens the welcome screen
cargo run --release -- path/to/thesis
```

On the welcome screen choose **New thesis** (creates `main.tex`, chapters,
`references.bib` and `papers/` from a template) or **Open** an existing folder
(any folder with a `.tex` file containing `\documentclass` works).

You need a TeX distribution to compile: MacTeX / TeX Live / MiKTeX / TinyTeX,
or Tectonic. It is found automatically (also in places like
`/Library/TeX/texbin` that apps started from Finder don't see on `PATH`). The
detected toolchain is shown in **Settings**.

## Portable / offline use

```sh
./scripts/package.sh
```

builds `dist/ThesisStudio/` containing the app (a `.app` bundle on macOS),
`portable.txt` (keeps preferences next to the app instead of in your user
profile), and an empty `tex/` folder. To compile on computers without TeX,
put a portable TeX distribution such as TinyTeX in `tex/` (see
`tex/README.txt`); it is used before any system TeX. Copy the folder and your
thesis folder to a USB stick and both work anywhere, offline.

Apart from push, pull and fetch in source control (which run only when you
click them), the app never uses the network. PDF rendering uses
[hayro](https://github.com/LaurenzV/hayro) (pure Rust) and the fonts are
bundled into the binary. UI text is set in
[Nunito](https://github.com/googlefonts/nunito) (SIL Open Font License, see
`assets/fonts/OFL-Nunito.txt`).

The app is not code-signed: on another Mac, open it the first time with
right-click → Open.

## Thesis folder layout

```text
my-thesis/
  main.tex, chapters/…     your LaTeX sources
  references.bib           generated from the library (don't edit by hand)
  papers/                  attached PDFs, named after their citation keys
  build/                   compiler output (PDF, logs, SyncTeX)
  .thesis/settings.json    workspace settings
  .thesis/library.json     papers, notes, ideas, annotations
  .thesis/whiteboards.json whiteboards
```

If you open a folder whose `.bib` was written by hand and the library is
empty, its entries are imported into the library first and the original is
kept as `references.bib.bak`.

Use `\bibliography{references}` (BibTeX/natbib) or
`\addbibresource{references.bib}` (biblatex).

## Keyboard shortcuts

On Windows and Linux, `⌘` means `Ctrl`.

| Shortcut | Action |
| --- | --- |
| `⌘S` | Save all (also compiles if "Compile when saving" is on) |
| `⌘B` / `⌘Enter` | Compile |
| `⌘J` | Show the cursor position in the PDF |
| `⌘`-click in PDF | Jump to the source line |
| `⌘F`, `⌘G`, `Shift+⌘G` | Find, next, previous |
| `⌘/` | Toggle comment |
| `Shift+⌘C` | Insert a citation from the library |
| `Shift+⌘N` | Add a paper |
| `⌘1` / `⌘2` / `⌘3` / `⌘4` | Write / Library / Source control / Whiteboard |
| `⌘Enter` in the commit message | Commit |
| `⌘W` | Close tab |
| `⌘`+scroll or pinch | Zoom the PDF |

You can also drop files onto the window: a PDF opens the add-paper form with
it attached, a `.bib` is imported, and a `.tex` file opens in the editor.

## Development

```sh
cargo test                            # unit, integration and headless UI tests
cargo test ui_screenshots -- --ignored  # renders screenshots to target/ui-screenshots (needs a GPU)
cargo clippy --all-targets
```

The tests that compile real documents skip themselves when no TeX is
installed.

| Module | Purpose |
| --- | --- |
| `bibtex.rs` | Entry types, BibTeX parser and writer, key generation |
| `library.rs` | Papers, notes, annotations, JSON storage, `.bib` export |
| `texscan.rs` | Citations, `\input` graph, outline, labels, TODOs, word count |
| `compiler.rs` | Toolchain discovery and the background compile job |
| `logparse.rs`, `synctex.rs` | TeX log diagnostics, PDF ↔ source mapping |
| `pdfview.rs` | PDF viewer, render thread, annotation tools |
| `editor.rs`, `highlight.rs` | The editor widget |
| `app.rs`, `*_view.rs`, `bibform.rs` | UI |

## Known limitations

- PDF text can't be selected, copied or searched yet. Highlights are
  rectangles you drag over the text, not text-based selections.
- No spell checker.
- Line-number gutter and highlighting are tuned for files up to a few hundred
  kilobytes (normal chapters); huge single-file theses will feel slower.
