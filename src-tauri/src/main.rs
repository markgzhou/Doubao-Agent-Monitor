#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_state;
mod monitor;
mod persist;
mod power;
mod sessions;
mod sources;
mod sysinfo_probe;
mod tray;

use app_state::AppState;
use tauri::{Emitter, Manager};

/// 项目地址（关于面板展示 + 一键在浏览器打开）
pub const PROJECT_URL: &str = "https://github.com/markgzhou/Doubao-Agent-Monitor";

/// 本机没装对应客户端时，来源行右侧按钮打开的下载页
pub const DOWNLOAD_DESKTOP_URL: &str = "https://www.doubao.com/download/desktop";
pub const DOWNLOAD_CLI_URL: &str = "https://www.doubao.com/work/docs/zh-cn/doubao-cli";

#[tauri::command]
fn get_status(state: tauri::State<'_, AppState>) -> Option<serde_json::Value> {
    state.inner.lock().ok().and_then(|g| g.latest.clone())
}

/// 豆包桌面版 / Doubao CLI 装没装（界面据此决定要不要显示下载按钮）
#[tauri::command]
fn clients_installed() -> serde_json::Value {
    let (desktop, cli) = sources::detect_installed();
    serde_json::json!({ "desktop": desktop, "cli": cli })
}

/// 打开对应客户端的下载页；which 只认 desktop / cli，避免变成任意 URL 跳板
#[tauri::command]
fn open_client_download(which: String) -> bool {
    let url = match which.as_str() {
        "desktop" => DOWNLOAD_DESKTOP_URL,
        "cli" => DOWNLOAD_CLI_URL,
        _ => return false,
    };
    open_url(url)
}

/// 供界面里的按钮调用（如暂停横幅上的「恢复监控」），与托盘菜单是同一套逻辑
#[tauri::command]
fn set_paused_cmd(app: tauri::AppHandle, paused: bool) {
    tray::set_paused(&app, paused);
    let _ = app.emit("refresh", ());
}

#[tauri::command]
fn app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

/// 界面上的「防止计算机进入休眠/睡眠」当前是否生效
#[tauri::command]
fn keep_awake_state() -> bool {
    power::is_on()
}

/// 勾选 / 取消「防止计算机进入休眠/睡眠」，返回设置后的实际状态。
///
/// 只影响本程序运行期间：不写任何系统设置，进程退出时申明自动失效，
/// 用户的电源计划始终是原来的样子。
#[tauri::command]
fn keep_awake_set(on: bool) -> bool {
    power::set(on)
}

/// 会话/Agent 目录名只允许单层普通名字，挡掉 `..`、斜杠、盘符
fn safe_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

/// 详情面板展开时才调：把这条 Agent 的任务原文整段读出来（表格里只有前 56 个字的摘要）
#[tauri::command]
fn task_full(source_label: String, session: String, agent: String) -> String {
    if !safe_component(&session) || !safe_component(&agent) {
        return String::new();
    }
    let Some(src) = sources::discover().into_iter().find(|s| s.label == source_label) else {
        return String::new();
    };
    let dir = src.root.join(&session).join("agents").join(&agent);
    let mut text = sessions::assignment_task_text(&dir, 6000);
    if text.is_empty() {
        text = sessions::task_from_trajectory(&dir.join("system").join("trajectory.jsonl"), 6000);
    }
    text
}

/// 用系统默认浏览器打开一个网址（rundll32 的 FileProtocolHandler，不额外引入依赖，也不会弹控制台）
fn open_url(url: &str) -> bool {
    std::process::Command::new("rundll32.exe")
        .arg("url.dll,FileProtocolHandler")
        .arg(url)
        .spawn()
        .is_ok()
}

#[tauri::command]
fn open_project_url() -> bool {
    open_url(PROJECT_URL)
}

#[tauri::command]
fn load_filter() -> Option<String> {
    persist::load_ui().filter
}

#[tauri::command]
fn save_filter(filter: String) {
    persist::save_filter(&filter);
}

/// 首次启动提示托盘图标可能被折叠，返回 true 表示本次需要提示
#[tauri::command]
fn take_tray_hint() -> bool {
    let st = persist::load_ui();
    if st.tray_hint_shown {
        false
    } else {
        persist::mark_tray_hint();
        true
    }
}

/// 让原生标题栏跟着界面主题走（浅色 / 深色）
fn apply_native_theme(app: &tauri::AppHandle, theme: &str) {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("main") {
        let t = if theme == "dark" {
            tauri::Theme::Dark
        } else {
            tauri::Theme::Light
        };
        let _ = w.set_theme(Some(t));
    }
}

/// 读取已保存的主题（缺省 = 浅色）
#[tauri::command]
fn load_theme() -> String {
    persist::load_theme()
}

/// 切换主题：落盘 + 同步原生标题栏
#[tauri::command]
fn save_theme(app: tauri::AppHandle, theme: String) {
    persist::save_theme(&theme);
    apply_native_theme(&app, &theme);
}

/// 只同步原生标题栏，不落盘（启动时页面已按 window.json 上色）
#[tauri::command]
fn sync_theme(app: tauri::AppHandle, theme: String) {
    apply_native_theme(&app, &theme);
}

pub fn show_main(app: &tauri::AppHandle) {
    // 显示窗口的同时把托盘第一项同步成「关闭主界面」
    tray::set_main_visible(app, true);
    let _ = app.emit("shown", ());
    let _ = app.emit("refresh", ());
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main(app);
        }))
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            get_status,
            clients_installed,
            open_client_download,
            set_paused_cmd,
            app_version,
            keep_awake_state,
            keep_awake_set,
            task_full,
            open_project_url,
            load_filter,
            save_filter,
            take_tray_hint,
            load_theme,
            save_theme,
            sync_theme
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            tray::init(&handle)?;

            if let Some(win) = app.get_webview_window("main") {
                let h = handle.clone();
                win.on_window_event(move |event| match event {
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        crate::persist::save_geom(&h);

                        let first = {
                            let inner = h.state::<AppState>().inner.clone();
                            let mut g = match inner.lock() {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                            if g.close_hint_shown {
                                false
                            } else {
                                g.close_hint_shown = true;
                                true
                            }
                        };

                        if first {
                            // 首次关窗：先让界面提示一次，再隐藏
                            let _ = h.emit("closing-to-tray", ());
                            let h2 = h.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(1200));
                                tray::set_main_visible(&h2, false);
                            });
                        } else {
                            tray::set_main_visible(&h, false);
                        }
                    }
                    // 最小化 = 收进通知区：任务栏不留条目，和点关闭按钮一个效果。
                    // 必须先 unminimize 再 hide，否则从托盘叫出来时窗口还停在「最小化」状态。
                    tauri::WindowEvent::Resized(_) => {
                        if let Some(w) = h.get_webview_window("main") {
                            if w.is_minimized().unwrap_or(false) {
                                let _ = w.unminimize();
                                tray::set_main_visible(&h, false);
                            }
                        }
                    }
                    _ => {}
                });
            }

            // 先按记忆恢复几何位置，再显示窗口，避免出现「先按默认尺寸显示、再跳一下」
            persist::restore_geom(&handle);
            // 主题也要在显示窗口之前套上，否则深色用户会看到一下白色标题栏
            apply_native_theme(&handle, &persist::load_theme());
            if let Some(w) = handle.get_webview_window("main") {
                let _ = w.show();
            }

            monitor::spawn(handle);
            // 「防止休眠」的工作线程常驻，只在勾选期间向系统申明，进程结束自动失效
            power::spawn_worker();
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { .. } = event {
                persist::save_geom(app);
                // 退出前显式放掉「防止休眠」的申明，确保用户机器的电源状态回到原样
                power::release();
            }
        });
}
