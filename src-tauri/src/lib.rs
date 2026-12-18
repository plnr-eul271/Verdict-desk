pub mod commands;
pub mod db;
pub mod error;
pub mod models;

use tauri::Manager;

pub fn run() {
    let result = tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| error::AppError::AppDataDir(error.to_string()))?;

            let db_state = db::initialize(&app_data_dir)?;
            app.manage(db_state);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![commands::get_db_health])
        .run(tauri::generate_context!());

    if let Err(error) = result {
        eprintln!("Failed to run Verdict Desk: {error}");
        std::process::exit(1);
    }
}
