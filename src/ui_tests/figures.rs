//! Pasting and dropping images into the editor, end to end.

use super::*;
use std::sync::Arc;

fn image(color: [u8; 3]) -> egui::ColorImage {
    egui::ColorImage::filled([40, 20], egui::Color32::from_rgb(color[0], color[1], color[2]))
}

fn drop_file(h: &mut Harness<'static, ThesisApp>, path: &Path) {
    h.input_mut().dropped_files.push(Arc::new(Dropped(path.to_path_buf())));
    h.run_steps(3);
}

/// The introduction open, with the cursor in the line that starts with `at`.
fn open_intro(h: &mut Harness<'static, ThesisApp>, root: &Path, at: &str) {
    let w = h.state_mut().ws.as_mut().unwrap();
    w.open_file(&root.join("chapters/introduction.tex"), None);
    let doc = w.editor.active_doc_mut().unwrap();
    let b = doc.text.find(at).unwrap();
    doc.select(b..b);
    h.run_steps(3);
}

#[test]
fn a_pasted_image_becomes_a_figure() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    open_intro(&mut h, &root, "Transformers");
    let before = editor_text(&h);
    h.event(egui::Event::PasteImage(Arc::new(image([200, 30, 30]))));
    h.run_steps(3);
    let block = |caption: &str| {
        format!("changed NLP.\n\\begin{{figure}}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{{figures/pasted-image.png}}\n  \\caption{{{caption}}}\n  \\label{{fig:pasted-image}}\n\\end{{figure}}\n% TODO")
    };
    assert!(editor_text(&h).contains(&block("Caption")), "{}", editor_text(&h));
    assert!(root.join("figures/pasted-image.png").is_file());

    // The caption is selected, Tab goes to the label.
    h.event(egui::Event::Text("A red box".into()));
    h.run_steps(2);
    assert!(editor_text(&h).contains(&block("A red box")), "{}", editor_text(&h));
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    h.event(egui::Event::Text("red".into()));
    h.run_steps(2);
    assert!(editor_text(&h).contains("\\label{fig:red}"), "{}", editor_text(&h));

    // Undo takes it all back.
    for _ in 0..6 {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(2);
    }
    assert_eq!(editor_text(&h), before);
}

#[test]
fn dropped_images_become_figures() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let src = dir.path().join("My Plot.png");
    std::fs::write(&src, "a picture").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);

    // main.tex opens with the cursor in the preamble: nothing happens but a message.
    let main = editor_text(&h);
    drop_file(&mut h, &src);
    assert_eq!(editor_text(&h), main);
    assert!(!root.join("figures/my-plot.png").exists());

    open_intro(&mut h, &root, "Deep learning");
    drop_file(&mut h, &src);
    let text = editor_text(&h);
    assert!(text.contains("{figures/my-plot.png}\n  \\caption{Caption}\n  \\label{fig:my-plot}"), "{text}");
    assert_eq!(std::fs::read(root.join("figures/my-plot.png")).unwrap(), b"a picture");

    // Not while another view is open.
    h.state_mut().ws.as_mut().unwrap().view = View::Library;
    h.run_steps(2);
    drop_file(&mut h, &src);
    assert_eq!(editor_text(&h), text);
}
