# Spine

A fast, offline desktop app for writing and organising LaTeX projects, written
in Rust ([egui](https://github.com/emilk/egui)). It needs no internet connection
and no services: everything lives in your project folder.

- **LaTeX editor**: syntax highlighting, tabs, line numbers, find & replace,
  `⌘/` comment toggling, autosave, and completion for `\cite{…}` (from your
  library), `\ref{…}` (from your labels) and `\begin{…}`. Commands complete
  as you type them, from LaTeX itself, from the packages you load (about 50
  common ones: amsmath, graphicx, hyperref, booktabs, siunitx, tikz,
  biblatex, cleveref, glossaries, algorithms, listings…) and from your own
  `\newcommand`s, also those in a `.sty` of the project: `\fr` gives
  `\frac{}{}`, and Tab moves between the arguments. `\usepackage{…}`
  completes package names, and the environments of the loaded packages
  (`align`, `tikzpicture`, `subfigure`…) complete after `\begin{`. In a list, Enter
  starts the next `\item` (Enter on an empty `\item` leaves the list, and
  `Shift+Enter` is a plain new line). Indentation guides show which lines go
  together. Tab inserts a tab, or spaces (1 to 8, in Settings > Editor); with
  lines selected, Tab indents them all and `Shift+Tab` takes a level away.
- **Format document** (`Shift+Option+F`, or the button next to Snippets):
  indents the open `.tex` file by its environments, displayed math and
  multi-line braces, removes trailing spaces and keeps one blank line at a
  time. It uses the tab or spaces set in Settings > Editor. Line breaks don't
  change, and neither does code (`verbatim`, `lstlisting`, `minted`…, and the
  environments you define with them). `⌘Z` undoes it in one step.
- **Search and replace in the whole project** (`Shift+⌘F`, or the magnifying
  glass next to Files): lists every match, in files that aren't open too, and
  shows what each line becomes. Untick the matches or files to leave out, then
  replace the rest at once; **Undo** takes it back in every file. Click a match
  to go to it. The `.bib` made from the library is searched but not changed:
  edit the paper in the library instead.
- **Rename a label or citation key** everywhere: with the cursor on it (in its
  `\label`, a `\ref`, a `\cite`…), press `F2` or right-click → **Rename label or
  citation key…**. Every file of the project changes, open or not, comments
  included, and so does the paper in the library. Changing a paper's key in the
  library updates its `\cite`s the same way. A name built by a macro of your own
  (`\newcommand{\secref}[1]{\ref{sec:#1}}`) isn't followed.
- **Images as figures**: paste a screenshot or a copied image (`⌘V`), or drop
  image files onto the window. The image is copied into `figures/` (or the
  `images/`, `img/`… folder your project already has) and a `figure` block is
  written at the cursor, with the caption selected; Tab goes to the label.
  Inside a `figure`, only the `\includegraphics` line is added. PNG, JPEG and
  EPS work; a dropped PDF goes to the library.
- **Compiler**: uses your local TeX (latexmk → pdflatex/xelatex/lualatex +
  BibTeX/Biber, or Tectonic). Errors and warnings link to the file and line.
  Glossaries and acronyms (the `glossaries` package with `\makeglossaries`)
  are made too, when the document has them: makeglossaries runs when the
  entries change, then LaTeX again so `\printglossaries` shows them.
- **PDF preview** next to the editor, with SyncTeX (like Overleaf):
  double-click a line of the source to find it in the PDF, and double-click
  in the PDF to jump to that line of the source. `⌘J` and `⌘`-click do the same.
  **+ TODO** above the PDF adds a comment from there: click a place on the page,
  type what is left to do and press Enter, and `% TODO: …` is written above the
  source line that made it (above the whole equation or code listing when it's
  in one), and listed in the TODO tab. The button stays on for the next one;
  Esc turns it off. Parts LaTeX makes by itself (table of contents,
  bibliography) have no line to put it above.
  `⌘F` searches the PDF after a click in it (the editor otherwise), and in
  the paper reader too. Drag the page with the mouse to move around, here and
  with the reader's hand tool. Links work in both places: click a citation to
  jump to its source in the bibliography, which is highlighted until the next
  click, and the same for sections, equations, figures and footnotes (in your
  own document this needs the `hyperref` package). Web links open in the
  browser.
- **Paper library**: add papers through a form that follows the BibTeX entry
  type (or paste BibTeX), import `.bib` files, attach PDFs. To change one
  detail, click it (title, authors, year, citation key…): only that one turns
  into an input. Enter or a click elsewhere saves it, Esc cancels, and **+ Add
  field** adds one that's empty. **Edit BibTeX** still opens the whole form.
  `references.bib` is generated automatically. Swipe left on a paper with two fingers on the
  trackpad (or right-click it) to delete it, after a confirmation. `⌘Z` brings
  it back with its PDF, notes and annotations, until you close the project or
  git replaces the library (a pull or a rollback).
- **Papers just for reading**: **Add PDFs…** (or drop PDFs onto the window)
  puts papers in the library without making them references: they're marked
  *not in .bib* and left out of `references.bib`. **Add to .bib** fills in
  their details when you need them; citing one in the project adds it by
  itself. An uncited reference can go back with **Out of .bib**.
- **Paper reader**: read attached PDFs in the app with a highlighter, pen,
  post-it notes and an eraser. The mouse tool selects text to copy (`⌘C`, or
  right-click → **Copy**): drag over it, double-click a word or triple-click a
  line. Scanned pages have no text to select. Click a highlight, drawing or
  note with it and press Delete to remove it. The highlighter selects text when you drag over
  text, and draws a box anywhere else (figures, scanned pages). Annotations are saved in the library and never
  change the PDF file. `⌘Z` and `Shift+⌘Z` undo and redo them.
- **Comments from other apps**: notes, highlights and text boxes that someone
  added to the PDF in Acrobat, Preview or the like can be read in the reader.
  Hover over one for its text, or click it with the hand or the mouse tool for
  its author, date and replies. The paper's overview lists them all. Spine
  doesn't change them.
- **Quote a highlight**: click a highlight in the reader, then **Send to
  editor** (or **To editor** next to it in the paper's overview). Its text goes
  in at the editor's cursor as a quote with its citation and page,
  ``` ``…''~\cite[p.~3]{key} ```, or as a `quote` block above 40 words.
  Words split at the end of a line are joined, and special characters are
  escaped. With the `csquotes` package loaded, `\enquote{…}` is used. The page
  is the printed one when the paper's *pages* field matches the length of the
  PDF, and the PDF's own page number otherwise. If the cursor isn't in the text
  of a `.tex` file, the quote is copied instead.
- **Search inside papers**: switch the library's search from **Details** to
  **Inside papers** to look for words in the text of every PDF, and in your
  comments and post-its on them. Each match shows its page and the words around
  it; click one to see it in the reader. The filters still apply, and words
  hyphenated at the end of a line are found. The PDFs are read the first time
  you search (scans have no text to find); the text is then kept on your
  computer, in `paper-text/` next to the preferences, not in the project.
- **Paper overview**: summary/notes, ideas for the project, tags, rating,
  reading status, date added / last opened / times opened, reading progress,
  the list of annotations, and every place the paper is cited in the project.
- **Function grapher**: see what a function looks like, in the
  sidebar. Type `y = …`, `x = …` (a function of y) or just an
  expression (`x sin(x)`, `1/x`, `sqrt(x)`); drag to move, scroll to zoom.
  Pick each curve's colour, width and dash, and the background, axes and grid
  colours, then **Copy TikZ**, **Insert in editor** or **Save as .tex…**: the
  `tikzpicture` (it needs only `\usepackage{tikz}`) draws exactly what the
  grapher shows. Saved with the project in `.spine/grapher.json`.
- **Calendar**: a habit tracker for the project. Days you work on it (typing,
  papers, whiteboards, graphs) are logged by themselves and make a streak. The
  wheel on the right logs how much you did, from "I opened the project" to
  "I gave it everything!", with a face that gets more excited as it goes up,
  and each day in the month keeps its face. Click a past day to log it too.
  Saved with the project in `.spine/worklog.json`. It can be your main
  calendar as well: link Google Calendar or Apple Calendar to see, add, change
  and delete events (repeating ones are only shown), or show any calendar from
  its iCal address. Linked accounts stay in your own preferences, never in the
  project, and the work log is never sent to them. See
  [Linking calendars](#linking-calendars).
- **Sidebar**: choose which tools (Library, Function grapher, Source control,
  Whiteboard, Calendar) show in the bar on the left, in Settings > Personalization, and
  drag the icons into the order you like. `⌘1`, `⌘2`… open the icons shown,
  counted from the top.
- **Chatbot**: a chat beside the editor for questions about LaTeX, wording
  and grammar (`Shift+⌘A`, or the speech-bubble icon in the editor's toolbar). It can include
  your selection (or the lines around the cursor) and the last compile errors.
  Like VS Code's chat, `⌘L` (or right-click → **Add to Chatbot**) adds the
  selection as a passage for the next question; add several, from any file.
  Whole files go too: right-click one in Files or in the editor, or use
  **+ Add file** (unsaved changes included; long files are cut). Code in an
  answer can be copied or inserted in place of the selection. Uses
  the AI key and model from Settings > AI.
- **AI providers**: [OpenRouter](https://openrouter.ai) (one key for many
  models, some free) or [Groq](https://groq.com) (fast open models, a free
  plan and a cheap paid one), chosen in Settings > AI. Each keeps its own key
  and model; keys can also come from `OPENROUTER_API_KEY` / `GROQ_API_KEY`.
- **Spell checking** in English (American and British) and French, offline:
  misspelled words in `.tex` files are underlined when you pause typing.
  Commands, math, citations, labels, code and comments are left out, and so
  are acronyms. Right-click an underlined word for corrections, or **Add … to
  dictionary** when it's right; right-click an added word to remove it again.
  It checks the languages the document loads (babel or polyglossia, English
  when there are none); choose one, both or none in Settings > Project, where
  the dictionary can be edited too. It's saved in `.spine/dictionary.json`, so
  it goes into source control with the project.
- **Project overview**: outline, TODO list (`% TODO …` and `\todo{…}`), word
  count, and citations missing from the library.
- **Source control** (git, VS Code style): commit with a message, stage or
  discard single files, see coloured diffs of changes and of any past commit,
  revert a commit or roll back to one, and push/pull to a remote (GitHub, a
  server, or a bare repository on a USB stick). Rolling back keeps the
  previous state on a `backup/before-rollback-…` branch and stashes
  uncommitted work, so nothing is lost. Uses the system `git`, or a portable
  one in a `git/` folder next to the app.
  Line endings are kept as LF on every computer (Spine adds a
  `.gitattributes` when the repository has none), and files whose only change
  is CRLF against LF are not listed, so switching between Windows and macOS
  doesn't mark unchanged files as modified.
- **Whiteboards**: sticky notes, text, shapes, arrows, free drawing and cards
  for library papers, with undo/redo, zoom and pan. Select anything (drag over
  empty space to select an area), move it, and resize it from the eight
  handles of the selection box (Shift keeps the proportions, Alt resizes from
  the centre); arrows are reshaped by dragging their ends. Arrow keys nudge,
  right-click to duplicate, delete or bring to front. Pan with the scroll
  wheel, Space-drag, middle-drag or the hand tool (H). A board can be started
  from the project outline. Saved with the project in
  `.spine/whiteboards.json`, which goes into source control even when the
  project's `.gitignore` leaves out `.spine/`. The scroll position and zoom
  stay on your computer, so looking around a board isn't a change.
- **Snippets** for each project: reusable LaTeX with places to fill in
  (`$1`, `${1:default}`, `$0`). Type a trigger and press Tab or Enter
  (Shift+Enter for a plain new line), or pick one from the Snippets toolbar
  menu. Tab and Shift+Tab move between the places.
  Manage them in Settings > Snippets, which has starter examples. Saved in
  `.spine/snippets.json`, so they go into source control with the project.
- **Undo/redo** per file, **compile on save**, **rebindable shortcuts** and
  an optional **vim mode** (see below).
- **Light, dark or system theme**, a single icon sidebar with tooltips, and a
  **guided tour** on first launch (replay it from Settings > Help). Panels
  (PDF, Chatbot, Files, Problems, the reader's notes) slide in and out in about
  a tenth of a second; turn that off in Settings > Personalization >
  Animations.

## Running

```sh
cargo run --release                 # opens the welcome screen
cargo run --release -- path/to/project
```

On the welcome screen choose **New project** (creates `main.tex`, chapters,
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

builds `dist/Spine/` containing the app (a `.app` bundle on macOS),
`portable.txt` (keeps preferences next to the app instead of in your user
profile), and an empty `tex/` folder. To compile on computers without TeX,
put a portable TeX distribution such as TinyTeX in `tex/` (see
`tex/README.txt`); it is used before any system TeX. Copy the folder and your
project folder to a USB stick and both work anywhere, offline.

Apart from push, pull and fetch in source control, AI requests (which run
only when you click them), and calendars you link (read while the Calendar is
open), the app never uses the network. PDF rendering uses
[hayro](https://github.com/LaurenzV/hayro) (pure Rust) and the fonts are
bundled into the binary. UI text is set in
[Nunito](https://github.com/googlefonts/nunito) (SIL Open Font License, see
`assets/fonts/OFL-Nunito.txt`). The spelling dictionaries are
[SCOWL](http://wordlist.sourceforge.net) for English and
[Grammalecte](https://grammalecte.net)'s for French (licenses in
`assets/dictionaries/`), read with
[spellbook](https://github.com/helix-editor/spellbook).

The app is not code-signed: on another Mac, open it the first time with
right-click → Open.

## Project folder layout

```text
my-project/
  main.tex, chapters/…     your LaTeX sources
  references.bib           generated from the library (don't edit by hand)
  papers/                  attached PDFs, named after their citation keys
  build/                   compiler output (PDF, logs, SyncTeX)
  .spine/settings.json     project settings (files, compiler)
  .spine/library.json      papers, notes, ideas, annotations
  .spine/whiteboards.json  whiteboards
  .spine/snippets.json     snippets
  .spine/worklog.json      days worked on the project, and how much
  .spine/dictionary.json   words added to the spelling dictionary
```

Your own preferences are kept apart from any project, in one global file:
appearance, editor options, autosave, compile on save, vim mode and
shortcuts. It's `~/Library/Application Support/spine/config.json` on macOS,
`%APPDATA%\spine\config.json` on Windows and `~/.config/spine/config.json`
on Linux, or `spine-data/` next to the app in portable mode. Settings > Help
shows both locations.

Projects made before the rename to Spine keep their data in `.thesis/`. That
folder is moved to `.spine/` the first time the project is opened, and
preferences from the old `thesis-studio` folder are copied over once.

If you open a folder whose `.bib` was written by hand and the library is
empty, its entries are imported into the library first and the original is
kept as `references.bib.bak`.

Use `\bibliography{references}` (BibTeX/natbib) or
`\addbibresource{references.bib}` (biblatex).

### Linking calendars

In the Calendar, **Calendars** links accounts:

- **Apple**: your Apple Account's e-mail address and an app-specific password,
  made at account.apple.com. It reaches the calendars kept in iCloud.
- **Google**: a sign-in in the browser. It needs an OAuth client ID (type
  "Desktop app", with the Google Calendar API turned on), pasted once in the
  window that opens. To build one into the releases instead, so nobody is
  asked, add `SPINE_GOOGLE_CLIENT_ID` and `SPINE_GOOGLE_CLIENT_SECRET` to the
  repository's Actions secrets.
- **By address**: any iCal link (`https://….ics` or `webcal://…`), read only.

The access is saved as plain text in your preferences file, like the AI keys.

### Glossaries

Load `glossaries` (with `acronym` for a list of acronyms), put
`\makeglossaries` in the preamble and `\printglossaries` where they go:

```latex
\usepackage[acronym]{glossaries}
\makeglossaries
\newglossaryentry{latex}{name=LaTeX, description={A typesetting system}}
\newacronym{pdf}{PDF}{Portable Document Format}
...
\printglossaries
```

Compiling runs makeglossaries for you (or makeglossaries-lite, which doesn't
need Perl). `\makenoidxglossaries` needs no tool at all. Tectonic can't make
glossaries, and bib2gls (glossaries-extra's `record` option) isn't run: the
compile log says so.

## Keyboard shortcuts

On Windows and Linux, `⌘` means `Ctrl`. These are the defaults. You can
change any of them in Settings > Shortcuts:
- Click **+** next to a command and press the new keys. Esc cancels.
- A shortcut needs ⌘, Ctrl or Alt, unless it's a function key, because plain
  letters are for typing.
- Taking a key that another command already uses moves it, and a message
  says which command lost it.
- **×** removes a key, **Reset** restores a command's defaults, and
  **Reset all** restores every command.
- Menus, tooltips and the tour always show your current keys.

This page sets the app's shortcuts only. Vim mode's own keys (motions,
operators, `:w`, `u`, `Ctrl+R`, `/` and so on) are fixed and can't be rebound.
While Vim mode is on, the page marks the commands vim takes over in the
editor (for example "vim: :w" next to Save).

Your changes are saved as overrides in the app config (`keybindings`), so a
command you never touched picks up any new default in later versions.

| Shortcut | Action |
| --- | --- |
| `⌘S` | Save all, then compile (turn off in Settings > Editor > "Compile when saving"). A save during a compile queues another compile. Autosave never compiles. |
| `⌘Z` / `Shift+⌘Z` or `⌘Y` | Undo / redo, per file (also undoes citation inserts, comment toggles and replace-all). In the library, per paper: annotations, notes, ideas, tags, status and rating; also deleting a paper (not BibTeX edits or attaching PDFs). |
| `⌘Enter` | Compile |
| `⌘B`, `⌘I`, `⌘U` | Bold, italic, underline (`\textbf`, `\textit`, `\underline`) in a LaTeX file: wraps the selection, or with nothing selected puts the cursor inside the braces. Pressing it again on wrapped text takes the command off. |
| `⌘E`, `Shift+⌘M` | Emphasis (`\emph`), monospace (`\texttt`), the same way |
| `F2` | Rename the label or citation key at the cursor everywhere it's used |
| `⌘J` | Show the cursor position in the PDF |
| `⌘`-click in PDF | Jump to the source line |
| `⌘F`, `⌘G`, `Shift+⌘G` | Find, next, previous |
| `Shift+⌘F` | Search and replace in all files |
| `⌘/` | Toggle comment |
| `Shift+Option+F` | Format document |
| `Shift+⌘C` | Insert a citation from the library |
| `Shift+⌘A` | Show or hide the chatbot |
| `⌘L` | Add the selection to the chatbot |
| `Shift+⌘N` | Add a paper |
| `⌘N` / `⌘O` | New project / open project |
| `⌘1`, `⌘2`, `⌘3`… | The first, second, third… tool in the sidebar, in the order you gave them (at first Write, Library, Function grapher, Source control, Whiteboard, Calendar) |
| `⌘Enter` in the commit message | Commit |
| `⌘W` | Close tab |
| `⌘`+scroll or pinch | Zoom the PDF |

### Vim mode

Turn it on or off in Settings > Editor > Keybindings. It starts in Normal mode,
and the status bar shows the mode (NORMAL, INSERT, VISUAL, VISUAL LINE), any
pending keys and the `:` command line. While it is on, vim's keys replace the
editor's own shortcuts:

| Instead of | Use |
| --- | --- |
| `⌘Z`, `Shift+⌘Z` | `u`, `Ctrl+R` |
| `⌘S` | `:w` (compiles too, like `⌘S`), `:wq`, `:x` |
| `⌘F`, `⌘G`, `Shift+⌘G` | `/`, `?`, `n`, `N`, `*`, `#` |
| `⌘W` | `:q` |

App-wide shortcuts such as `⌘Enter`, `⌘J`, `⌘1` to `⌘5`, `Shift+⌘C`, copy and
paste keep working.

What's supported:
- Motions: `h j k l w b e W B E 0 ^ $ gg G { } %`, `f t F T ; ,`, `Ctrl+D` / `Ctrl+U`, all with counts.
- Operators: `d c y > < gu gU g~`, each with a motion, doubled for the whole line (`dd`, `>>`), or with a text object (`iw aw i{ a{ i( i[ i" …`).
- Commands: `x X r s S D C Y p P J ~ o O i a I A v V`.
- Ex commands: `:<line>`.

`Esc` or `Ctrl+[` returns to Normal mode. Yanks also go to the system clipboard.

You can also drop files onto the window: PDFs go in the library for reading
(not in the `.bib`), a `.bib` is imported, a `.tex` file opens in the editor, and
an image becomes a figure in the open `.tex` file.

## Logs

Spine writes a diagnostic log, `logs/spine.log`, next to its preferences
file (in `spine-data/logs/` in portable mode). **Settings > Help > Open log
folder** opens it; send `spine.log` along with a bug report. It records
what the app did (projects opened, compiles and their errors, git commands,
updates, AI requests, file operations, every message shown on screen) and
any crash with its backtrace. API keys and passwords in remote URLs are
never written. The file is rotated at 5 MB (the previous one is kept as
`spine.old.log`).

Set `SPINE_LOG=debug` (or `trace`) for more detail, such as every git
command and file save. Debug builds log at `debug` and also print to the
terminal.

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
| `paper_search.rs` | The text of the library's PDFs, kept on disk, and searching it |
| `pdfview.rs` | PDF viewer, render thread, annotation tools |
| `figures.rs` | Images pasted or dropped: names, storage, the `figure` block |
| `editor.rs`, `highlight.rs` | The editor widget |
| `app.rs`, `*_view.rs`, `bibform.rs` | UI |

## Known limitations

- No spell checker.
- Line-number gutter and highlighting are tuned for files up to a few hundred
  kilobytes (normal chapters); huge single-file projects will feel slower.
