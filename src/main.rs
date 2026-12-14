mod account;
mod config;
mod imapx;
mod mime;
mod oauth;
mod smtpx;
mod totp;
mod ui;
mod worker;

use eframe::egui;

fn main() -> eframe::Result {
    let config = config::load();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1024.0, 720.0])
            .with_min_inner_size([720.0, 480.0])
            .with_title("RustyMail"),
        ..Default::default()
    };

    eframe::run_native(
        "RustyMail",
        options,
        Box::new(|_cc| {
            ui::install_fonts();
            Ok(Box::new(ui::App::new(config)))
        }),
    )
}
