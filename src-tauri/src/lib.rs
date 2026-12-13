pub mod commands;
pub mod state;

// 算法层已抽到独立 crate，两个外壳共用同一份实现。
pub use photo_core::imaging;

use state::AppState;

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            commands::open_photo,
            commands::render,
            commands::apply,
            commands::auto_matte,
            commands::brush,
            commands::reset_matte,
            commands::pick_background_image,
            commands::pick_pool,
            commands::clear_pool,
            commands::render_layout,
            commands::export_photo,
            commands::export_layout,
            commands::capabilities,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start PhotoStudio");
}
