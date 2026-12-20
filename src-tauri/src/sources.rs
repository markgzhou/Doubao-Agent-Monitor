use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Desktop,
    Cli,
}

impl Kind {
    pub fn key(&self) -> &'static str {
        match self {
            Kind::Desktop => "desktop",
            Kind::Cli => "cli",
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Kind::Desktop => "桌面版",
            Kind::Cli => "CLI",
        }
    }
}

#[derive(Clone)]
pub struct Source {
    pub kind: Kind,
    pub label: String,
    pub root: PathBuf,
}

/// 探测两套客户端的数据根目录。
/// 桌面版：%LOCALAPPDATA%\Doubao\User Data\<配置目录>\.doubao\agent_mode\workspace\.sessions
///         （配置目录可能是 Default、Profile 1、Profile 2 …，一律不按名字过滤，谁有 .sessions 谁算一个源）
/// CLI   ：%LOCALAPPDATA%\doubao_cli\agent_mode\*\workspace\.sessions
pub fn discover() -> Vec<Source> {
    let mut out: Vec<Source> = Vec::new();
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return out;
    };

    // 桌面版：Chromium 的默认配置目录叫 "Default"，不以 Profile 开头，
    // 所以这里只认「目录下是否存在 .sessions」，不认目录名。
    let user_data = local.join("Doubao").join("User Data");
    if let Ok(rd) = std::fs::read_dir(&user_data) {
        for e in rd.flatten() {
            let dir = e.path();
            if !dir.is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let root = dir
                .join(".doubao")
                .join("agent_mode")
                .join("workspace")
                .join(".sessions");
            if root.is_dir() {
                out.push(Source {
                    kind: Kind::Desktop,
                    label: format!("桌面版 · {}", name),
                    root,
                });
            }
        }
    }

    // CLI
    let cli_root = local.join("doubao_cli").join("agent_mode");
    if let Ok(rd) = std::fs::read_dir(&cli_root) {
        for e in rd.flatten() {
            let path = e.path();
            if !path.is_dir() {
                continue;
            }
            let root = path.join("workspace").join(".sessions");
            if root.is_dir() {
                out.push(Source {
                    kind: Kind::Cli,
                    label: format!("CLI · {}", e.file_name().to_string_lossy()),
                    root,
                });
            }
        }
    }

    // 桌面版优先，其次按路径排序，保证界面上顺序稳定
    out.sort_by(|a, b| {
        let ka = (a.kind as u8, a.root.to_string_lossy().to_lowercase());
        let kb = (b.kind as u8, b.root.to_string_lossy().to_lowercase());
        ka.cmp(&kb)
    });
    out
}

/// 判断两套客户端「装在机器上」没有。
/// 桌面版：安装/运行会留下 %LOCALAPPDATA%\Doubao\{User Data,Application} 之一；
/// CLI   ：%LOCALAPPDATA%\doubao_cli（安装目录）或 PATH 上能找到 doubao 命令。
/// 只看文件系统，不启动任何进程，也不读注册表。
pub fn detect_installed() -> (bool, bool) {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);

    let desktop = local.as_ref().map_or(false, |l| {
        let d = l.join("Doubao");
        d.join("User Data").is_dir()
            || d.join("Application").is_dir()
            || l.join("Programs").join("Doubao").is_dir()
    });

    let cli_local = local.as_ref().map_or(false, |l| {
        let d = l.join("doubao_cli");
        d.join("app").join("current").join("doubao.exe").exists() || d.is_dir()
    });
    let cli = cli_local || on_path("doubao");

    (desktop, cli)
}

/// 在 PATH 里找可执行文件（doubao.exe / doubao.cmd / doubao.bat / doubao），不 spawn 进程
fn on_path(stem: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&paths) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for ext in ["exe", "cmd", "bat", "ps1"] {
            if dir.join(format!("{}.{}", stem, ext)).is_file() {
                return true;
            }
        }
        if dir.join(stem).is_file() {
            return true;
        }
    }
    false
}

/// L3：一个数据源都没找到时，给出可读的排查提示
pub fn diagnose() -> String {
    if std::env::var_os("LOCALAPPDATA").is_none() {
        return "读不到 %LOCALAPPDATA% 环境变量。".to_string();
    }
    let (desktop, cli) = detect_installed();

    let mut found: Vec<&str> = Vec::new();
    if desktop {
        found.push("豆包桌面版");
    }
    if cli {
        found.push("Doubao CLI");
    }

    if found.is_empty() {
        "未检测到豆包桌面版或 Doubao CLI。请先安装并启动其一。".to_string()
    } else {
        format!(
            "检测到 {}，但还没有产生 Agent 会话。请启动客户端并进入办公/Agent 模式，跑一次任务后这里会自动出现数据。",
            found.join(" 与 ")
        )
    }
}
