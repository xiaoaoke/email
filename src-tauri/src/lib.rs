mod commands;
mod core;
mod storage;

use core::idle::{IdleManager, MailUpdatedPayload};
use std::path::PathBuf;
use std::sync::Mutex;
use storage::db::Database;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalPosition, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

pub struct AppState {
    pub db: Database,
    pub cache_dir: PathBuf,
    pub idle_manager: IdleManager,
    pub latest_popup: Mutex<Option<MailUpdatedPayload>>,
}

pub fn restore_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    if let Some(popup) = app.get_webview_window("mail-popup") {
        let _ = popup.hide();
    }
}

/// 在屏幕右下角任务栏上方弹出独立置顶新邮件提醒小窗（即使主窗口隐藏到托盘也 100% 必弹）
pub fn show_mail_popup(app: &AppHandle, payload: &MailUpdatedPayload) {
    if let Ok(mut guard) = app.state::<AppState>().latest_popup.lock() {
        *guard = Some(payload.clone());
    }

    const POPUP_W: f64 = 348.0;
    const POPUP_H: f64 = 98.0;
    const MARGIN_RIGHT: f64 = 16.0;
    const MARGIN_BOTTOM: f64 = 56.0;

    let (pos_x, pos_y) = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            let scale = m.scale_factor();
            let logical_w = m.size().width as f64 / scale;
            let logical_h = m.size().height as f64 / scale;
            (
                (logical_w - POPUP_W - MARGIN_RIGHT).max(0.0),
                (logical_h - POPUP_H - MARGIN_BOTTOM).max(0.0),
            )
        })
        .unwrap_or((1000.0, 620.0));

    if let Some(popup) = app.get_webview_window("mail-popup") {
        let _ = popup.set_position(LogicalPosition::new(pos_x, pos_y));
        let _ = popup.show();
        let _ = popup.emit("popup-mail-alert", payload.clone());
    } else if let Ok(popup) = WebviewWindowBuilder::new(
        app,
        "mail-popup",
        WebviewUrl::App("index.html?mode=notify".into()),
    )
    .title("聚邮 · 新邮件提醒")
    .inner_size(POPUP_W, POPUP_H)
    .position(pos_x, pos_y)
    .decorations(false)
    .resizable(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .focused(false)
    .build()
    {
        let _ = popup.show();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    tauri::Builder::default()
        // 单实例保护必须作为首个插件注册：已有进程运行时直接唤醒主窗口，禁止多开进程与重复托盘图标
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            restore_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .on_window_event(|window, event| {
            // 主窗口点击右上角叉号时隐藏到系统托盘驻留，不退出程序
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(|app| {
            let app_dir = app
                .path()
                .app_data_dir()
                .expect("无法获取应用数据目录");
            let cache_dir = app_dir.join("cache");
            std::fs::create_dir_all(&cache_dir)?;
            let db_path = app_dir.join("email_client.db");
            let db = Database::open(&db_path)?;
            core::proxy::clean_legacy_proxy(&db)?;
            let idle_manager = IdleManager::new();
            app.manage(AppState {
                db,
                cache_dir,
                idle_manager,
                latest_popup: Mutex::new(None),
            });

            // 构建系统托盘图标与右键菜单
            let show_item = MenuItem::with_id(app, "show", "打开主窗口", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出程序", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("聚邮")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => restore_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        restore_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            app.state::<AppState>()
                .idle_manager
                .start_all(app.handle().clone());
            Ok(())
        })
        .invoke_handler({
            let dispatch: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                commands::health_check,
                commands::detect_provider,
                commands::list_providers,
                commands::test_account_connection,
                commands::add_account,
                commands::add_oauth_account,
                commands::get_network_oauth_settings,
                commands::save_network_oauth_settings,
                commands::list_accounts,
                commands::rename_account,
                commands::update_account,
                commands::reorder_accounts,
                commands::delete_account,
                commands::list_folders,
                commands::sync_account,
                commands::load_older_messages,
                commands::list_messages,
                commands::get_message_detail,
                commands::set_message_seen,
                commands::set_message_flagged,
                commands::send_email,
                commands::delete_message,
                commands::move_message,
                commands::batch_set_seen,
                commands::mark_all_seen,
                commands::batch_delete_messages,
                commands::batch_move_messages,
                commands::save_draft,
                commands::list_drafts,
                commands::delete_draft,
                commands::reauthorize_oauth_account,
                commands::list_contacts,
                commands::get_cache_stats,
                commands::clear_local_cache,
                commands::get_app_preferences,
                commands::save_app_preferences,
                commands::export_config_bundle,
                commands::import_config_bundle,
                commands::write_backup_file,
                commands::read_backup_file,
                commands::open_attachment,
                commands::save_attachment_as,
                commands::search_messages,
                commands::list_thread_messages,
                commands::list_all_attachments,
                commands::get_latest_popup,
                commands::open_main_from_popup,
                commands::dismiss_popup,
                commands::get_translation_settings,
                commands::save_translation_settings,
                commands::translate_message_texts,
            ];
            move |invoke: tauri::ipc::Invoke<tauri::Wry>| {
                let allowed = command_allowed(
                    invoke.message.webview_ref().label(),
                    invoke.message.command(),
                );
                allowed && dispatch(invoke)
            }
        })
        .run(tauri::generate_context!())
        .expect("启动 Tauri 应用失败");
}

fn command_allowed(window: &str, command: &str) -> bool {
    match window {
        "main" => true,
        "mail-popup" => matches!(
            command,
            "get_latest_popup" | "open_main_from_popup" | "dismiss_popup"
        ),
        _ => false,
    }
}

#[test]
fn notification_window_only_accepts_popup_commands() {
    assert!(command_allowed("mail-popup", "dismiss_popup"));
    for name in [
        "export_config_bundle",
        "read_backup_file",
        "write_backup_file",
        "send_email",
    ] {
        assert!(!command_allowed("mail-popup", name));
        assert!(!command_allowed("unknown", name));
        assert!(command_allowed("main", name));
    }
}
