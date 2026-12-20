use crate::app_state::{AppState, Baseline};
use crate::persist;
use crate::sessions;
use crate::sources;
use crate::sysinfo_probe;
use chrono::{DateTime, Local};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use sysinfo::System;

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn is_paused(app: &AppHandle) -> bool {
    let inner = app.state::<AppState>().inner.clone();
    let paused = match inner.lock() {
        Ok(g) => g.paused,
        Err(_) => false,
    };
    paused
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let mut sys = System::new();
        // 给窗口一点时间先出首帧
        std::thread::sleep(Duration::from_millis(150));

        loop {
            let paused = is_paused(&app);
            if !paused {
                let payload = tick(&app, &mut sys);
                let inner = app.state::<AppState>().inner.clone();
                if let Ok(mut g) = inner.lock() {
                    g.latest = Some(payload.clone());
                    g.tick += 1;
                }
                let _ = app.emit("status", &payload);
                let _ = persist::write_status(&payload);
            }

            let interval = {
                let inner = app.state::<AppState>().inner.clone();
                let v = match inner.lock() {
                    Ok(g) => g.interval_secs.max(1),
                    Err(_) => 3,
                };
                v
            };
            let target = if paused {
                Duration::from_millis(300)
            } else {
                Duration::from_secs(interval)
            };
            let start = Instant::now();
            while start.elapsed() < target {
                std::thread::sleep(Duration::from_millis(120));
                if is_paused(&app) != paused {
                    break;
                }
            }
        }
    });
}

fn tick(app: &AppHandle, sys: &mut System) -> Value {
    let now = Local::now();
    let srcs = sources::discover();
    let inner = app.state::<AppState>().inner.clone();
    let mut g = match inner.lock() {
        Ok(g) => g,
        Err(_) => return json!({"error": "state_locked"}),
    };
    let interval = g.interval_secs.max(1) as f64;

    let mut rows: Vec<Value> = Vec::new();
    let mut source_stats: Vec<Value> = Vec::new();
    let mut running = 0usize;
    let mut waiting = 0usize;
    let mut thinking = 0usize;
    let mut idle_n = 0usize;
    let mut done = 0usize;

    for src in &srcs {
        let mut src_count = 0usize;
        let sessions_iter = std::fs::read_dir(&src.root);

        if let Ok(sessions_iter) = sessions_iter {
            for s in sessions_iter.flatten() {
                let spath = s.path();
                if !spath.is_dir() {
                    continue;
                }
                let session_id = spath
                    .file_name()
                    .map(|x| x.to_string_lossy().to_string())
                    .unwrap_or_default();
                let created = std::fs::metadata(&spath)
                    .ok()
                    .and_then(|m| m.created().ok())
                    .map(|t| DateTime::<Local>::from(t).format("%H:%M:%S").to_string())
                    .unwrap_or_default();

                let Ok(agents_iter) = std::fs::read_dir(spath.join("agents")) else {
                    continue;
                };
                for a in agents_iter.flatten() {
                    let apath = a.path();
                    if !apath.is_dir() {
                        continue;
                    }
                    let agent_id = apath
                        .file_name()
                        .map(|x| x.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let traj = apath.join("system").join("trajectory.jsonl");
                    let key = traj.to_string_lossy().to_string();

                    let (len, mtime) = match std::fs::metadata(&traj) {
                        Ok(m) => (m.len(), m.modified().ok()),
                        Err(_) => (0u64, None),
                    };

                    // 首次见到：把已有内容当基线，不算「刚写入」
                    let mut fresh = false;
                    if !g.baselines.contains_key(&key) {
                        let recs = if len > 0 {
                            sessions::count_lines(&traj, 0, len)
                        } else {
                            0
                        };
                        g.baselines.insert(
                            key.clone(),
                            Baseline {
                                offset: len,
                                recs,
                                rate: 0.0,
                                task: String::new(),
                                role: String::new(),
                                asg_mtime: None,
                            },
                        );
                        fresh = true;
                    }

                    let Some(b) = g.baselines.get_mut(&key) else {
                        continue;
                    };

                    if len < b.offset {
                        b.offset = 0;
                        b.recs = 0;
                    }
                    let delta = len.saturating_sub(b.offset);
                    if delta > 0 {
                        b.recs += sessions::count_lines(&traj, b.offset, len);
                        b.rate = round1(delta as f64 / 1024.0 / interval);
                    } else {
                        b.rate = 0.0;
                    }
                    b.offset = len;

                    let (asg_role, asg_task, asg_mtime) = sessions::assignment_info(&apath);
                    if b.asg_mtime != asg_mtime {
                        b.asg_mtime = asg_mtime;
                        if !asg_task.is_empty() {
                            b.task = asg_task;
                        }
                        b.role = asg_role;
                    }
                    if b.task.is_empty() && len > 0 {
                        b.task = sessions::task_from_trajectory(&traj, 48);
                    }

                    let idle = match mtime {
                        Some(m) => now
                            .signed_duration_since(DateTime::<Local>::from(m))
                            .num_seconds()
                            .max(0),
                        None => -1,
                    };
                    let role = if len > 0 {
                        sessions::read_tail_role(&traj, len).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let eff_delta = if fresh { 0 } else { delta };

                    let state = if eff_delta > 0 {
                        "RUNNING"
                    } else if (0..=20).contains(&idle) {
                        if role == "tool" {
                            "WAITING_TOOL"
                        } else {
                            "THINKING"
                        }
                    } else if role == "tool" && (0..=300).contains(&idle) {
                        "WAITING_TOOL"
                    } else if (0..=180).contains(&idle) {
                        "THINKING"
                    } else if (0..=1800).contains(&idle) {
                        "IDLE"
                    } else {
                        "DONE"
                    };

                    match state {
                        "RUNNING" => running += 1,
                        "WAITING_TOOL" => waiting += 1,
                        "THINKING" => thinking += 1,
                        "IDLE" => idle_n += 1,
                        _ => done += 1,
                    }

                    rows.push(json!({
                        "session": session_id,
                        "agent": agent_id,
                        "created": created,
                        "bytes": len,
                        "records": b.recs,
                        "rateKBps": b.rate,
                        "role": role,
                        "agentRole": b.role,
                        "idleSec": idle,
                        "lastWrite": mtime.map(|m| DateTime::<Local>::from(m).format("%H:%M:%S").to_string()).unwrap_or_default(),
                        "task": b.task,
                        "state": state,
                        "source": src.kind.key(),
                        "sourceLabel": src.label,
                    }));
                    src_count += 1;
                }
            }
        }

        source_stats.push(json!({
            "kind": src.kind.key(),
            "name": src.kind.name(),
            "label": src.label,
            "root": src.root.to_string_lossy(),
            "agents": src_count,
        }));
    }

    let snap = sysinfo_probe::sample(sys);
    let (dd, dc) = match g.prev_cpu {
        Some((pd, pc)) => (
            round1((snap.desktop - pd).max(0.0)),
            round1((snap.cli - pc).max(0.0)),
        ),
        None => (0.0, 0.0),
    };
    g.prev_cpu = Some((snap.desktop, snap.cli));

    let active = running + waiting + thinking;
    let total = rows.len();
    g.history.push_back(json!({
        "t": now.format("%H:%M:%S").to_string(),
        "running": active,
        "total": total,
    }));
    while g.history.len() > 60 {
        g.history.pop_front();
    }
    let history: Vec<Value> = g.history.iter().cloned().collect();

    let root_desc = if srcs.len() == 1 {
        srcs[0].root.to_string_lossy().to_string()
    } else if srcs.is_empty() {
        String::new()
    } else {
        format!("{} 个数据源", srcs.len())
    };

    let note = if srcs.is_empty() {
        sources::diagnose()
    } else {
        String::new()
    };

    json!({
        "ts": now.format("%H:%M:%S").to_string(),
        "tsFull": now.format("%Y-%m-%d %H:%M:%S").to_string(),
        "root": root_desc,
        "tick": g.tick + 1,
        "interval": interval as u64,
        "paused": false,
        "machine": {
            "host": std::env::var("COMPUTERNAME").unwrap_or_default(),
            "procs": snap.procs,
            "cpuTotal": round1(snap.desktop + snap.cli),
            "cpuDelta": round1(dd + dc),
            "cpuDesktop": round1(snap.desktop),
            "cpuCli": round1(snap.cli),
            "cpuDeltaDesktop": dd,
            "cpuDeltaCli": dc,
        },
        "summary": {
            "total": total,
            "running": running,
            "waiting_tool": waiting,
            "thinking": thinking,
            "idle": idle_n,
            "done": done,
        },
        "sources": source_stats,
        "history": history,
        "agents": rows,
        "note": note,
    })
}
