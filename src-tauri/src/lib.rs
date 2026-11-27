pub mod agent;
pub mod client;
pub mod commands;
pub mod compact;
pub mod config;
pub mod dto;
pub mod events;
pub mod state;
pub mod tasks;
pub mod tools;

use client::ServerClient;
use config::Config;
use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let config = Config::from_env().expect("the app's configuration could not be read");
    let server = ServerClient::new(config.server_url.clone());
    let state = AppState::new(config, server);

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::login,
            commands::logout,
            commands::list_models,
            commands::list_conversations,
            commands::create_conversation,
            commands::get_conversation,
            commands::update_conversation,
            commands::delete_conversation,
            commands::switch_branch,
            commands::send_message,
            commands::fork_message,
            commands::cancel_run,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
