//! Tray menu, close-to-tray and the start-in-tray behavior.

use tauri::{
    App, AppHandle, Manager, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_notification::NotificationExt;

pub(crate) const MAIN_WINDOW_LABEL: &str = "main";
pub(crate) const TRAY_ID_SHOW: &str = "show";
pub(crate) const TRAY_ID_QUIT: &str = "quit";

/// Tray icon with 창 표시 / 종료; left click shows the window.
pub(crate) fn build_tray(app: &App) -> tauri::Result<()> {
    // QUIRK(WUMA-75): the menu handler unwraps the window and show/focus.
    let quit_menu = MenuItem::with_id(app, TRAY_ID_QUIT, "종료", true, None::<&str>)?;
    let show_menu = MenuItem::with_id(app, TRAY_ID_SHOW, "창 표시", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_menu, &quit_menu])?;

    let _tray = TrayIconBuilder::new()
        .icon(app.default_window_icon().unwrap().clone())
        .on_menu_event(|app, event| {
            let window = app.get_webview_window(MAIN_WINDOW_LABEL).unwrap();
            match event.id.as_ref() {
                TRAY_ID_QUIT => {
                    app.exit(0);
                }
                TRAY_ID_SHOW => {
                    window.show().unwrap();
                    window.set_focus().unwrap();
                    #[cfg(target_os = "macos")]
                    crate::platform::macos::hotkey::emit_current_status(app);
                }
                _ => {}
            }
        })
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => {
                show_main_window(tray.app_handle());
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// Shows the main window, even one hidden in the tray, and focuses it.
pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.show();
        let _ = window.set_focus();
    }
    #[cfg(target_os = "macos")]
    crate::platform::macos::hotkey::emit_current_status(app);
}

/// Closing the window hides it; the app keeps tracking from the tray.
pub(crate) fn install_close_to_tray(app: &App) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let window_handle = window.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                window_handle.hide().unwrap();
                api.prevent_close();
            }
        });
    }
}

/// Shows the window, or with start-in-tray only posts a notification.
pub(crate) fn show_or_notify_on_start(handle: &AppHandle, start_in_tray: bool) {
    if !start_in_tray {
        show_main_window(handle);
    } else if let Err(e) = handle
        .notification()
        .builder()
        .title("명조 맵스 트래커")
        .body("프로그램이 시스템 트레이에서 실행 중입니다.")
        .show()
    {
        log::error!("알림 발송 실패: {}", e);
    }
}
