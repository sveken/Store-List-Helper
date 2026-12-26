#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod export;
mod import;
mod model;
mod report;
mod sample;
mod storage;
mod ui;
mod update;
mod winopen;
mod winprint;

use std::{env, fs, ptr};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        // Release builds have no console. Surface startup failures in Windows.
        let text: Vec<_> = error.encode_utf16().chain([0]).collect();
        unsafe {
            MessageBoxW(
                ptr::null_mut(),
                text.as_ptr(),
                windows_sys::w!("Store List Helper"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

fn run() -> Result<(), String> {
    let mut folder =
        env::current_exe().map_err(|e| format!("Could not locate the application. {e}"))?;
    folder.set_file_name("data");
    fs::create_dir_all(&folder).map_err(|e| {
        format!("Move the application to a writable folder. Could not create data folder. {e}")
    })?;
    let session = update::Session::open(&folder)?;
    let (send, receive) = std::sync::mpsc::channel();
    let mut storage = storage::Storage::open(&folder.join("workspace.db"))?;
    let data = match storage.load()? {
        Some(data) => data,
        None => {
            let demo = sample::workspace();
            storage.save(&demo)?;
            demo
        }
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_drag_and_drop(true)
            .with_inner_size([1220.0, 805.0])
            .with_min_inner_size([920.0, 570.0])
            .with_icon(ui::icon()),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Store List Helper",
        options,
        Box::new(move |cc| {
            let mut app = ui::App::new(&cc.egui_ctx, data, storage);
            app.enable_updates(&folder, send);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| format!("Could not start the order editor. {e}"))?;
    // The editor, its worker UI and SQLite connection have been dropped.
    if let Ok(pending) = receive.try_recv() {
        session.install(pending)?;
    }
    Ok(())
}
