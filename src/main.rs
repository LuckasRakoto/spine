//! Spine — an offline desktop app to write, compile and organise a
//! LaTeX thesis: editor, compiler, PDF preview, and a paper library with
//! notes, annotations and automatic BibTeX.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ai;
mod app;
mod assistant;
mod assistant_view;
mod bibform;
mod bibtex;
mod calendar;
mod calendar_view;
mod cli;
mod compiler;
mod config;
mod editor;
mod file_edits;
mod figures;
mod file_ops;
mod fsutil;
mod git;
mod git_view;
mod grapher;
mod grapher_view;
mod highlight;
mod history;
mod keymap;
mod snippets;
mod icons;
mod job;
mod json_merge;
mod library;
mod library_view;
mod logging;
mod logparse;
mod new_thesis;
mod packages;
mod paper_search;
mod pdfview;
mod search;
mod search_view;
mod settings_view;
mod spell;
mod synctex;
mod texscan;
mod theme;
mod tools;
mod tour;
#[cfg(test)]
mod ui_tests;
mod update;
mod vim;
mod whiteboard;
mod whiteboard_view;
mod workspace;
mod write_view;

fn main() -> eframe::Result {
    // git runs `spine merge-json BASE OURS THEIRS` to merge .spine files.
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == json_merge::DRIVER_ARG) {
        std::process::exit(json_merge::driver(&args[2..]));
    }
    logging::init();
    // Optional first argument: a folder or file to open (the spine command).
    let open = cli::arg();
    // The version an update replaced, if any.
    update::clean_up();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Spine")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([800.0, 500.0])
            .with_drag_and_drop(true)
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/spine-256.png")).expect("bundled icon")),
        ..Default::default()
    };
    if let Some(p) = &open {
        log::info!("opening from the command line: {}", p.display());
    }
    let result = eframe::run_native("Spine", options, Box::new(move |cc| Ok(Box::new(app::ThesisApp::new(cc, open)))));
    match &result {
        Ok(()) => log::info!("==== Spine closed ===="),
        Err(e) => log::error!("the window could not run: {e}"),
    }
    log::logger().flush();
    result
}
