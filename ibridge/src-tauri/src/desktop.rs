use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{App, LogicalSize, Manager, PhysicalSize, State, WebviewWindow};

struct Restore {
    size: PhysicalSize<u32>,
    maximized: bool,
    pinned: bool,
}

#[derive(Default)]
pub struct MiniState(Mutex<Option<Restore>>);

#[tauri::command]
pub async fn set_mini_window(
    window: WebviewWindow,
    state: State<'_, MiniState>,
    enabled: bool,
) -> Result<bool, String> {
    let mut saved = state
        .0
        .lock()
        .map_err(|_| "Window state unavailable".to_string())?;
    let err = |e: tauri::Error| e.to_string();
    if enabled {
        if saved.is_none() {
            if window.is_fullscreen().map_err(err)? {
                return Err("Exit fullscreen before resizing the mini player".into());
            }
            *saved = Some(Restore {
                size: window.inner_size().map_err(err)?,
                maximized: window.is_maximized().map_err(err)?,
                pinned: window.is_always_on_top().unwrap_or(false),
            });
        }
        if window.is_maximized().map_err(err)? {
            window.unmaximize().map_err(err)?;
        }
        window
            .set_size(LogicalSize::new(440.0, 510.0))
            .map_err(err)?;
    } else if let Some(previous) = saved.as_ref() {
        window.set_always_on_top(previous.pinned).map_err(err)?;
        window.set_size(previous.size).map_err(err)?;
        if previous.maximized {
            window.maximize().map_err(err)?;
        }
        *saved = None;
    }
    Ok(window.is_always_on_top().unwrap_or(false))
}

#[tauri::command]
pub async fn set_mini_pin(
    window: WebviewWindow,
    state: State<'_, MiniState>,
    enabled: bool,
) -> Result<bool, String> {
    let saved = state
        .0
        .lock()
        .map_err(|_| "Window state unavailable".to_string())?;
    if saved.is_none() {
        return Err("Mini window has not been activated".into());
    }
    window
        .set_always_on_top(enabled)
        .map_err(|e| e.to_string())?;
    Ok(window.is_always_on_top().unwrap_or(false))
}

pub fn setup_tray(app: &mut App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "ibridge-show", "Show iBridge", true, None::<&str>)?;
    let minimize = MenuItem::with_id(
        app,
        "ibridge-minimize",
        "Minimize window",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "ibridge-quit", "Quit GUI", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &minimize, &quit])?;
    let mut builder = TrayIconBuilder::with_id("ibridge-tray")
        .menu(&menu)
        .tooltip("iBridge")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "ibridge-show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
            "ibridge-minimize" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.minimize();
                }
            }
            "ibridge-quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    } else {
        let mut rgba = vec![0u8; 32 * 32 * 4];
        for y in 3..29 {
            for x in 7..25 {
                let i = (y * 32 + x) * 4;
                let border = x < 10 || x >= 22 || y < 6 || y >= 26;
                rgba[i..i + 4].copy_from_slice(if border {
                    &[166, 200, 255, 255]
                } else {
                    &[34, 48, 70, 255]
                });
            }
        }
        builder = builder.icon(tauri::image::Image::new_owned(rgba, 32, 32));
    }
    let tray = builder.build(app)?;
    app.manage(tray);
    Ok(())
}
