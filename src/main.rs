#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod app;
mod camera;
mod export;
mod loader;
mod logs;
mod renderer;
mod samples;
mod theme;
mod thumbnail;

fn main() -> eframe::Result {
    // Used by the File Explorer plug-in: --thumbnail <model> <output> <size>
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 4 && args[0] == "--thumbnail" {
        let size = args[3].to_str().and_then(|s| s.parse().ok()).unwrap_or(256);
        let done = thumbnail::write(args[1].as_ref(), args[2].as_ref(), size);
        std::process::exit(i32::from(done.is_err()));
    }
    logs::catch_panics();
    // Set when a file is opened with this app, or passed on the command line.
    let open = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Polyview")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("the built-in icon is a valid PNG"),
            )
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Polyview",
        options,
        Box::new(|cc| Ok(Box::new(app::ViewerApp::new(cc, open)?))),
    )
}

use eframe::egui;
