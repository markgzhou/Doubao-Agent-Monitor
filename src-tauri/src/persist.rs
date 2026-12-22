use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::error::Error;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Geom {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct UiState {
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub geom: Option<Geom>,
    #[serde(default)]
    pub tray_hint_shown: bool,
    /// 界面主题："light"（默认）或 "dark"
    #[serde(default)]
    pub theme: Option<String>,
}

pub fn data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let dir = base.join("DoubaoAgentMonitor");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn window_json() -> Option<PathBuf> {
    Some(data_dir()?.join("window.json"))
}

/// status.json 原子写（临时文件 + rename），供外部脚本消费
pub fn write_status(v: &Value) -> Result<(), Box<dyn Error>> {
    let Some(dir) = data_dir() else {
        return Ok(());
    };
    let tmp = dir.join("status.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(v)?)?;
    std::fs::rename(&tmp, dir.join("status.json"))?;
    Ok(())
}

pub fn load_ui() -> UiState {
    let Some(p) = window_json() else {
        return UiState::default();
    };
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_ui(st: &UiState) {
    let Some(p) = window_json() else {
        return;
    };
    if let Ok(s) = serde_json::to_string_pretty(st) {
        let _ = std::fs::write(p, s);
    }
}

pub fn save_filter(filter: &str) {
    let mut st = load_ui();
    st.filter = Some(filter.to_string());
    save_ui(&st);
}

pub fn mark_tray_hint() {
    let mut st = load_ui();
    if !st.tray_hint_shown {
        st.tray_hint_shown = true;
        save_ui(&st);
    }
}

/// 主题：缺省值即浅色（用户要求默认浅色）
pub fn load_theme() -> String {
    match load_ui().theme.as_deref() {
        Some("dark") => "dark".to_string(),
        _ => "light".to_string(),
    }
}

pub fn save_theme(theme: &str) {
    let mut st = load_ui();
    st.theme = Some(if theme == "dark" { "dark" } else { "light" }.to_string());
    save_ui(&st);
}

/// 保存窗口几何，保留已有 filter
pub fn save_geom(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.inner_size()) else {
        return;
    };
    let mut st = load_ui();
    st.geom = Some(Geom {
        x: pos.x,
        y: pos.y,
        w: size.width,
        h: size.height,
    });
    save_ui(&st);
}

/// 启动时恢复上次窗口位置与尺寸
pub fn restore_geom(app: &AppHandle) {
    let st = load_ui();
    let Some(g) = st.geom else {
        return;
    };
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let _ = win.set_position(PhysicalPosition::new(g.x, g.y));
    // 下限与 tauri.conf.json 的 minWidth/minHeight 保持一致（960×600），
    // 否则旧配置里存过更小的尺寸时，恢复出来会低于新的最小宽度
    let _ = win.set_size(PhysicalSize::new(g.w.max(960), g.h.max(600)));
}
