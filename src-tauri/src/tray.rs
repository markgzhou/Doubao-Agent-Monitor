use crate::app_state::AppState;
use serde_json::Value;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

pub struct TrayHandles {
    pub show: MenuItem<Wry>,
    pub start: MenuItem<Wry>,
    pub pause: MenuItem<Wry>,
}

pub const TITLE: &str = "豆包 Agent 监控";
pub const TITLE_PAUSED: &str = "豆包 Agent 监控（已暂停）";

/// 第一个菜单项是「显示/关闭主界面」的开关，文字随窗口可见状态切换
pub const LABEL_SHOW: &str = "显示主界面";
pub const LABEL_HIDE: &str = "关闭主界面";

/// 只更新第一个菜单项的文字，不改变窗口状态
fn sync_main_label(app: &AppHandle, visible: bool) {
    let item = app.try_state::<TrayHandles>().map(|h| h.show.clone());
    if let Some(item) = item {
        let _ = item.set_text(if visible { LABEL_HIDE } else { LABEL_SHOW });
    }
}

/// 显示或隐藏主界面，并同步菜单项文字（所有入口都走这里，避免文字与实际状态不一致）
pub fn set_main_visible(app: &AppHandle, visible: bool) {
    if let Some(w) = app.get_webview_window("main") {
        if visible {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        } else {
            let _ = w.hide();
        }
    }
    sync_main_label(app, visible);
}

/// 按当前实际可见状态取反，供菜单项与左键单击共用
pub fn toggle_main(app: &AppHandle) {
    let visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    set_main_visible(app, !visible);
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    // 初始时主窗口是可见的，所以第一项显示「关闭主界面」
    let show = MenuItem::with_id(app, "show", LABEL_HIDE, true, None::<&str>)?;
    let start = MenuItem::with_id(app, "start", "开始监控", false, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "暂停监控", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let about = MenuItem::with_id(app, "about", "关于", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出程序", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &start, &pause, &sep, &about, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("豆包 Agent 监控")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => toggle_main(app),
            "about" => {
                // 关于面板在界面里显示，先把窗口叫出来
                crate::show_main(app);
                let _ = app.emit("about", ());
            }
            "start" => set_paused(app, false),
            "pause" => set_paused(app, true),
            "quit" => {
                crate::persist::save_geom(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::show_main(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;

    app.manage(TrayHandles { show, start, pause });
    Ok(())
}

/// 切换监控状态：同时更新菜单互斥状态、落盘快照与前端提示
pub fn set_paused(app: &AppHandle, paused: bool) {
    let snapshot = {
        let inner = app.state::<AppState>().inner.clone();
        let mut g = match inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        g.paused = paused;
        if !paused {
            // 恢复监控必须重建基线，否则暂停期间的文件增长会被误判为「运行中」
            g.baselines.clear();
        }
        if let Some(v) = g.latest.as_mut() {
            if let Some(o) = v.as_object_mut() {
                o.insert("paused".to_string(), Value::Bool(paused));
            }
        }
        g.latest.clone()
    };

    if let Some(snap) = snapshot {
        let _ = crate::persist::write_status(&snap);
    }
    if let Some(h) = app.try_state::<TrayHandles>() {
        let _ = h.start.set_enabled(paused);
        let _ = h.pause.set_enabled(!paused);
    }

    // 标题栏与托盘 tooltip 同步体现暂停状态：窗口被别的窗口挡住时也能一眼看到
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_title(if paused { TITLE_PAUSED } else { TITLE });
    }
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some(if paused {
            "豆包 Agent 监控 · 已暂停"
        } else {
            TITLE
        }));
    }

    let _ = app.emit("paused", paused);
}
