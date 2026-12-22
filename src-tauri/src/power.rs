//! 运行期「防止系统休眠 / 睡眠」
//!
//! 做法是向 Windows 申明「这条线程还需要系统醒着」（SetThreadExecutionState），
//! 属于会话级的运行时请求：不写注册表、不改电源计划、不装服务，
//! 所以用户机器上没有任何「被改过的配置」需要还原。
//!
//! 这个申明天然随进程退出而失效（线程结束 / 进程结束都会自动清掉），
//! 即使程序被任务管理器强杀或崩溃，也不会把用户的机器留在「永不休眠」的状态。
//! 可以随时用 `powercfg /requests` 看到申请者，程序退出后该条目随之消失。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;
use std::time::Duration;

/// 界面勾选状态：true = 正在阻止系统休眠
static KEEP_AWAKE: AtomicBool = AtomicBool::new(false);

/// 唤醒工作线程的信号（勾选/取消时立刻生效，不必等轮询）
static WAKE: OnceLock<Sender<()>> = OnceLock::new();

pub fn is_on() -> bool {
    KEEP_AWAKE.load(Ordering::SeqCst)
}

/// 设置勾选状态，返回设置后的实际状态。
///
/// 注意：这里只改「本程序要不要拖住系统」这一个开关，用户自己的电源计划、
/// 屏幕熄灭时间、休眠设置一概不碰，所以取消勾选或退出程序后就是用户原来的状态。
pub fn set(on: bool) -> bool {
    KEEP_AWAKE.store(on, Ordering::SeqCst);
    if let Some(tx) = WAKE.get() {
        let _ = tx.send(());
    }
    on
}

/// 退出前调用：先把开关放下，让工作线程尽快释放申明（进程结束时系统也会兜底清理）
pub fn release() {
    set(false);
}

/// 启动一次工作线程（setup 里调用一次即可）。
///
/// SetThreadExecutionState 的 ES_CONTINUOUS 状态是「按线程」记的：必须在同一个线程里
/// 置位与释放，并且只要那条线程活着就一直有效。所以这里专职开一条线程来做这件事。
#[cfg(windows)]
pub fn spawn_worker() {
    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};

    let (tx, rx) = mpsc::channel::<()>();
    let _ = WAKE.set(tx);

    std::thread::spawn(move || {
        let mut asserted = false;
        loop {
            let want = KEEP_AWAKE.load(Ordering::SeqCst);
            if want != asserted {
                // 勾选：ES_CONTINUOUS + ES_SYSTEM_REQUIRED = 在取消之前系统不进睡眠/休眠
                // 取消：只发 ES_CONTINUOUS，等于撤销本线程的申请，回到系统原设置
                let flags = if want {
                    ES_CONTINUOUS | ES_SYSTEM_REQUIRED
                } else {
                    ES_CONTINUOUS
                };
                unsafe {
                    SetThreadExecutionState(flags);
                }
                asserted = want;
            }
            // 常态在这里阻塞，勾选状态一变就被 send 叫醒；60 秒超时只是兜底重查
            let _ = rx.recv_timeout(Duration::from_secs(60));
        }
    });
}

/// 非 Windows 平台没有这个能力：保持接口存在，勾选后不产生任何效果
#[cfg(not(windows))]
pub fn spawn_worker() {}
