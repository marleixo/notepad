mod app;
mod session;
#[cfg(target_os = "macos")]
mod macos_menu;

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([900.0, 640.0])
            .with_title("Notepad"),
        ..Default::default()
    };
    eframe::run_native("Notepad", opts, Box::new(|cc| {
        match app::App::new(&cc.egui_ctx) {
            Ok(app) => Ok(Box::new(app)),
            Err(error) => {
                rfd::MessageDialog::new()
                    .set_title("Notepad session error")
                    .set_description(error.to_string())
                    .show();
                Err(Box::new(error))
            }
        }
    }))
}
