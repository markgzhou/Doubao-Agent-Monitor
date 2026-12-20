use sysinfo::{ProcessesToUpdate, System};

/// 按进程路径把 CPU 时间拆成「桌面版」与「CLI」两段。
/// 进程名不区分大小写，`doubao` 会同时命中两个产品，所以必须看 exe 路径。
pub struct CpuSnapshot {
    pub procs: usize,
    pub desktop: f64,
    pub cli: f64,
}

#[cfg(windows)]
fn process_cpu_seconds(pid: u32) -> f64 {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
    }

    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return 0.0;
        };
        if handle.is_invalid() {
            return 0.0;
        }
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let mut total = 0.0;
        if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user).is_ok() {
            // FILETIME 单位为 100ns
            total = (ft_to_u64(kernel) + ft_to_u64(user)) as f64 / 10_000_000.0;
        }
        let _ = CloseHandle(handle);
        total
    }
}

#[cfg(not(windows))]
fn process_cpu_seconds(_pid: u32) -> f64 {
    0.0
}

pub fn sample(sys: &mut System) -> CpuSnapshot {
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let mut desktop = 0.0f64;
    let mut cli = 0.0f64;
    let mut procs = 0usize;

    for p in sys.processes().values() {
        let name = p.name().to_string_lossy().to_lowercase();
        if !name.starts_with("doubao") || name.contains("helper") {
            continue;
        }
        procs += 1;
        let cpu = process_cpu_seconds(p.pid().as_u32());
        let exe = p
            .exe()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if exe.contains("doubao_cli") {
            cli += cpu;
        } else if exe.contains("\\doubao\\") || exe.contains("/doubao/") {
            desktop += cpu;
        } else {
            // 取不到路径时退化为按文件名大小写判断：桌面版为 Doubao.exe
            let raw = p.name().to_string_lossy().to_string();
            if raw.starts_with("Doubao") {
                desktop += cpu;
            } else {
                cli += cpu;
            }
        }
    }

    CpuSnapshot {
        procs,
        desktop,
        cli,
    }
}
