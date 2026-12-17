use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
fn main() {
    let data = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let pdf = Pdf::new(data).unwrap();
    let cache = RenderCache::new();
    let t = std::time::Instant::now();
    for (i, page) in pdf.pages().iter().enumerate() {
        let pm = render(page, &cache, &InterpreterSettings::default(), &RenderSettings::default(),
            &PixmapSettings { x_scale: 2.0, y_scale: 2.0, bg_color: hayro::vello_cpu::color::palette::css::WHITE });
        println!("page {i} {}x{} {:?}", pm.width(), pm.height(), page.render_dimensions());
        std::fs::write(format!("{}/p{i}.png", std::env::args().nth(2).unwrap()), pm.into_png().unwrap()).unwrap();
    }
    println!("{:?}", t.elapsed());
}
