// Markdowsando - Library root
// Tauri application setup. Commands are in commands.rs.

mod commands;
use commands::*;
use std::path::PathBuf;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let window = app.get_webview_window("main").unwrap();
            // Dynamically set title if a CLI file was passed
            let title = match get_cli_file() {
                Some(ref path) => {
                    let basename = PathBuf::from(path)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    format!("Markdowsando — {}", basename)
                }
                None => "Markdowsando".to_string(),
            };
            let _ = window.set_title(&title);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_cli_file,
            read_file_content,
            save_file_content,
            file_info,
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao iniciar o Markdowsando");
}
