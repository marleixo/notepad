mod app;

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([900.0, 640.0])
            .with_title("Notepad"),
        ..Default::default()
    };
    eframe::run_native("Notepad", opts, Box::new(|_cc| Ok(Box::new(app::App::new()))))
}
