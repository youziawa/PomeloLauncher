#![windows_subsystem = "windows"]

//! PomeloLauncher 桌面外壳（Tauri 2）
//!
//! 业务逻辑全部在 `pomelo-core` / `pomelo-downloader`，本层只做薄封装与事件桥接。
//! 命令实现按领域拆分在 `commands/`，共享状态与守卫在 `state.rs`。

mod commands;
mod credentials;
mod error;
mod services;
mod state;

use commands::accounts::*;
use commands::content::*;
use commands::diagnostics::*;
use commands::folders::*;
use commands::installer::*;
use commands::instances::*;
use commands::java::*;
use commands::launch::*;
use commands::modpacks::*;
use commands::news::*;
use commands::resources::*;
use commands::system::*;
use pomelo_core::instance::InstanceStore;
use state::{apply_net_from_cfg, AppState};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::Emitter;

fn main() {
    let store = InstanceStore::new(InstanceStore::default_root());
    std::fs::create_dir_all(store.shared_dir()).ok();
    let data_root = pomelo_core::config::migrate_legacy_layout(&store.root);
    let cfg = pomelo_core::config::load_config(&data_root);
    apply_net_from_cfg(&cfg);
    let args_vec: Vec<String> = std::env::args().collect();
    let quick_launch_id = args_vec
        .windows(2)
        .find(|w| w[0] == "--launch")
        .map(|w| w[1].clone());

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            store,
            data_root,
            game: Arc::new(Mutex::new(None)),
            game_user_stopped: Arc::new(AtomicBool::new(false)),
            tasks: Arc::new(Mutex::new(HashMap::new())),
            launch_cancel: Arc::new(AtomicBool::new(false)),
            installing_instances: Arc::new(Mutex::new(HashSet::new())),
            installer_active: Arc::new(AtomicUsize::new(0)),
        })
        .setup(move |app| {
            services::webview_drop::install_webview_drop_bridge(app.handle());
            if let Some(target_id) = quick_launch_id {
                let ah = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(900));
                    let _ = ah.emit("quick-launch", target_id);
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system_info,
            load_config,
            save_config,
            export_config,
            import_config,
            get_cache_stats,
            get_system_memory,
            clear_cache,
            list_wallpapers,
            read_wallpaper_file,
            pick_wallpaper,
            open_background_dir,
            pause_download_task,
            resume_download_task,
            cancel_download_task,
            list_java,
            rescan_java_cmd,
            pick_and_add_java,
            add_java_path,
            remove_custom_java_cmd,
            list_zulu_packages,
            install_zulu_java,
            uninstall_zulu_java,
            open_zulu_dir,
            list_versions,
            list_loader_versions,
            list_instances,
            list_game_folders,
            detect_official_folder,
            pick_game_folder,
            add_game_folder,
            remove_game_folder,
            select_game_folder,
            rename_game_folder,
            open_game_folder,
            rescan_game_folder,
            game_running,
            stop_game,
            create_instance,
            change_instance_loader,
            update_instance,
            rename_instance,
            clone_instance,
            migrate_instance,
            verify_instance,
            repair_instance,
            export_launch_script,
            export_mrpack,
            delete_instance,
            open_data_dir,
            open_external_url,
            open_instance_dir,
            open_instance_subdir,
            pick_instance_icon,
            clear_instance_icon,
            read_instance_icon,
            create_desktop_shortcut,
            list_instance_content,
            set_mod_enabled,
            delete_mod,
            set_resourcepacks,
            set_active_shader,
            read_screenshot,
            delete_screenshot,
            pick_and_install_mods,
            install_dropped_content,
            install_dropped_content_path,
            import_dropped_modpack,
            import_modpack_path,
            check_mod_updates,
            update_instance_mod,
            install_instance,
            install_mod,
            list_mod_versions,
            search_curseforge,
            search_modrinth,
            list_curse_files,
            install_curse_file,
            install_curse_dep,
            import_mrpack,
            install_online_modpack,
            check_modpack_update,
            update_modpack,
            fetch_news,
            open_news_webview,
            resize_news_webview,
            close_news_webview,
            preflight_check_instance,
            get_crash_rules_status,
            update_crash_rules,
            check_app_update,
            download_and_apply_update,
            delete_save,
            backup_save,
            add_game_server,
            remove_game_server,
            probe_game_server,
            set_net_direct,
            set_net_config,
            list_mod_deps,
            yggdrasil_login,
            yggdrasil_skin,
            mojang_skin,
            get_ms_profile_assets,
            upload_ms_skin,
            reset_ms_skin,
            set_ms_cape,
            diagnose_msa_network,
            preview_yggdrasil_drop,
            list_yggdrasil_servers,
            remember_yggdrasil_server,
            launch_instance,
            cancel_launch,
            list_accounts,
            add_offline_account,
            remove_account,
            save_account,
            refresh_ms_account,
            refresh_yggdrasil_account,
            ms_browser_login,
            diagnose_crash,
            export_help_pack,
            read_log
        ])
        .run(tauri::generate_context!())
        .expect("error while running PomeloLauncher");
}
