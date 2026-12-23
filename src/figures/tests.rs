use super::*;

#[test]
fn names_are_plain() {
    assert_eq!(plain_stem("Résultats (final)"), "resultats-final");
    assert_eq!(plain_stem("Screenshot 2026-12-23 at 10.05.01"), "screenshot-2026-12-23-at-10-05-01");
    assert_eq!(plain_stem("a_b%c#d"), "a-b-c-d");
    assert_eq!(plain_stem("\u{56fe}"), "image");
}

#[test]
fn imports_into_the_folder_the_project_uses() {
    let d = tempfile::tempdir().unwrap();
    let (root, other) = (d.path().join("project"), d.path().join("downloads"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let src = other.join("My Plot.PNG");
    std::fs::write(&src, "one").unwrap();
    assert_eq!(import(&root, &src).unwrap(), "figures/my-plot.png", "figures/ is made");
    assert_eq!(import(&root, &src).unwrap(), "figures/my-plot.png", "the same picture isn't stored twice");
    std::fs::write(&src, "two").unwrap();
    assert_eq!(import(&root, &src).unwrap(), "figures/my-plot-2.png", "another one doesn't replace it");
    assert_eq!(std::fs::read(root.join("figures/my-plot.png")).unwrap(), b"one");
    assert!(src.is_file(), "the original stays");

    std::fs::rename(root.join("figures"), root.join("images")).unwrap();
    std::fs::write(&src, "three").unwrap();
    assert_eq!(import(&root, &src).unwrap(), "images/my-plot-3.png");

    // Already in the project: used as it is, unless its name is trouble.
    std::fs::create_dir_all(root.join("chapters")).unwrap();
    std::fs::write(root.join("chapters/A_1.jpg"), "a").unwrap();
    assert_eq!(import(&root, &root.join("chapters/A_1.jpg")).unwrap(), "chapters/A_1.jpg");
    std::fs::write(root.join("chapters/50% #1.jpg"), "b").unwrap();
    assert_eq!(import(&root, &root.join("chapters/50% #1.jpg")).unwrap(), "images/50-1.jpg");
}

#[test]
fn pictures_latex_cannot_show_are_refused() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("photo.webp");
    std::fs::write(&src, "x").unwrap();
    assert!(is_image(&src) && !is_image(Path::new("a.pdf")) && !is_image(Path::new("png")));
    assert!(import(d.path(), &src).unwrap_err().contains("PNG or JPEG"));
    assert!(import(d.path(), &d.path().join("gone.png")).unwrap_err().contains("Couldn't read"));
    assert!(!d.path().join("figures").exists(), "nothing was written");
}

#[test]
fn pasted_pixels_become_a_png() {
    let d = tempfile::tempdir().unwrap();
    let read = |rel: &str| {
        let file = std::io::BufReader::new(std::fs::File::open(d.path().join(rel)).unwrap());
        let mut r = png::Decoder::new(file).read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        (info.width, info.height, info.color_type, buf)
    };
    let opaque = egui::ColorImage::from_rgb([2, 1], &[255, 0, 0, 0, 0, 255]);
    let rel = save_pasted(d.path(), &opaque).unwrap();
    assert_eq!(rel, "figures/pasted-image.png");
    assert_eq!(read(&rel), (2, 1, png::ColorType::Rgb, vec![255, 0, 0, 0, 0, 255]));
    let clear = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[255, 255, 255, 128]);
    let rel = save_pasted(d.path(), &clear).unwrap();
    assert_eq!(rel, "figures/pasted-image-2.png");
    assert_eq!(read(&rel), (1, 1, png::ColorType::Rgba, vec![255, 255, 255, 128]));
}

#[test]
fn blocks_have_places_and_labels_of_their_own() {
    let rels = |n: usize| vec!["figures/plot.png".to_string(); n];
    let e = crate::snippets::expand(&snippet_body(&rels(1), false, &|_| false), "");
    assert_eq!(
        e.text,
        "\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{figures/plot.png}\n  \\caption{Caption}\n  \\label{fig:plot}\n\\end{figure}"
    );
    assert_eq!((&e.text[e.stops[0].clone()], &e.text[e.stops[1].clone()]), ("Caption", "plot"));

    let e = crate::snippets::expand(&snippet_body(&rels(6), false, &|l| l == "fig:plot"), "");
    for n in 2..=7 {
        assert_eq!(e.text.matches(&format!("\\label{{fig:plot-{n}}}")).count(), 1, "{}", e.text);
    }
    assert!(!e.text.contains('$'), "{}", e.text);
    assert_eq!(snippet_body(&rels(1), true, &|_| false), "\\includegraphics[width=0.8\\linewidth]{figures/plot.png}");
}
