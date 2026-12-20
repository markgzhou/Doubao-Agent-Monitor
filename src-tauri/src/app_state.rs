use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// 单个 trajectory 的采样基线
#[derive(Clone, Default)]
pub struct Baseline {
    pub offset: u64,
    pub recs: u64,
    pub rate: f64,
    pub task: String,
    pub role: String,
    pub asg_mtime: Option<SystemTime>,
}

pub struct Inner {
    pub paused: bool,
    pub interval_secs: u64,
    pub latest: Option<Value>,
    pub baselines: HashMap<String, Baseline>,
    pub history: VecDeque<Value>,
    pub tick: u64,
    pub prev_cpu: Option<(f64, f64)>,
    /// 首次关窗提示是否已展示过
    pub close_hint_shown: bool,
}

pub struct AppState {
    pub inner: Arc<Mutex<Inner>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                paused: false,
                interval_secs: 3,
                latest: None,
                baselines: HashMap::new(),
                history: VecDeque::new(),
                tick: 0,
                prev_cpu: None,
                close_hint_shown: false,
            })),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
