use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::SystemTime;

/// 从文件尾部 8KB 取最后一条可解析记录的 role（不整文件读）
pub fn read_tail_role(path: &Path, len: u64) -> Option<String> {
    if len == 0 {
        return None;
    }
    let take = len.min(8192) as usize;
    let mut f = File::open(path).ok()?;
    f.seek(SeekFrom::Start(len - take as u64)).ok()?;
    let mut buf = vec![0u8; take];
    let n = f.read(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf[..n]);
    for line in text.lines().rev() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(t) {
            if let Some(r) = v.get("role").and_then(|x| x.as_str()) {
                return Some(r.to_string());
            }
        }
    }
    None
}

/// 增量统计新增了多少条记录（只读 [from, to) 区间，1MB 分块）
pub fn count_lines(path: &Path, from: u64, to: u64) -> u64 {
    if to <= from {
        return 0;
    }
    let Ok(mut f) = File::open(path) else {
        return 0;
    };
    if f.seek(SeekFrom::Start(from)).is_err() {
        return 0;
    }
    let mut remaining = to - from;
    let mut buf = vec![0u8; 1024 * 1024];
    let mut count: u64 = 0;
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        match f.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => {
                count += buf[..n].iter().filter(|b| **b == b'\n').count() as u64;
                remaining -= n as u64;
            }
            Err(_) => break,
        }
    }
    count
}

fn truncate_chars(s: &str, max: usize) -> String {
    if max == 0 {
        return s.to_string();
    }
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// 取 assignment.md 里「最后一次需求」后面的正文（压缩空白）。
/// 表格里只放前 56 个字，点开详情时再用 assignment_task_text 取全文。
fn requirement_tail(text: &str) -> String {
    let keys = ["需求", "Requirement", "Task:"];
    let mut best: Option<usize> = None;
    for k in keys {
        if let Some(idx) = text.rfind(k) {
            if best.map(|i| idx > i).unwrap_or(true) {
                best = Some(idx + k.len());
            }
        }
    }
    match best {
        Some(end) => text[end.min(text.len())..]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        None => String::new(),
    }
}

/// 详情面板用的完整任务文本：max = 0 表示不截断
pub fn assignment_task_text(agent_dir: &Path, max: usize) -> String {
    let f = agent_dir.join("system").join("assignment.md");
    let Ok(meta) = std::fs::metadata(&f) else {
        return String::new();
    };
    if meta.len() > 1024 * 1024 {
        return String::new();
    }
    let text = std::fs::read_to_string(&f).unwrap_or_default();
    truncate_chars(&requirement_tail(&text), max)
}

/// 从 system\assignment.md 取 Role 与最后一次需求描述
pub fn assignment_info(agent_dir: &Path) -> (String, String, Option<SystemTime>) {
    let f = agent_dir.join("system").join("assignment.md");
    let Ok(meta) = std::fs::metadata(&f) else {
        return (String::new(), String::new(), None);
    };
    let mtime = meta.modified().ok();
    if meta.len() > 256 * 1024 {
        return (String::new(), String::new(), mtime);
    }
    let text = std::fs::read_to_string(&f).unwrap_or_default();

    let mut role = String::new();
    for line in text.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("- Role:") {
            role = rest.trim().to_string();
            break;
        }
    }

    let task = truncate_chars(&requirement_tail(&text), 56);

    (role, task, mtime)
}

/// 退化方案：取 trajectory 首条 user 记录的开头，作为任务标签（只读首 8KB）
pub fn task_from_trajectory(path: &Path, max: usize) -> String {
    let Ok(mut f) = File::open(path) else {
        return String::new();
    };
    let mut buf = vec![0u8; 8192];
    let Ok(n) = f.read(&mut buf) else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&buf[..n]);
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(t) {
            if v.get("role").and_then(|x| x.as_str()) == Some("user") {
                if let Some(c) = v.get("content").and_then(|x| x.as_str()) {
                    let collapsed = c.split_whitespace().collect::<Vec<_>>().join(" ");
                    return truncate_chars(&collapsed, max);
                }
            }
        }
    }
    String::new()
}
