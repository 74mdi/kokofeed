// Windows: no console window next to the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod keystore;
mod prefs;
mod signin;
mod theme;

fn main() -> iced::Result {
    iced::application(app::App::boot, app::App::update, app::App::view)
        .subscription(app::App::subscription)
        .title("Kokofeed")
        .theme(app::App::theme)
        .font(include_bytes!("../../design/fonts/PaperMono-Regular.subset.ttf").as_slice())
        .font(include_bytes!("../../design/fonts/PaperMono-Medium.subset.ttf").as_slice())
        .default_font(iced::Font::with_name("Paper Mono"))
        .run()
}
