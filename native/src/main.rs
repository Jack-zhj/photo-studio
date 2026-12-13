#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// 二进制名叫 PhotoStudio（用户看到的 exe 名），crate 名会因此不是 snake_case。
#![allow(non_snake_case)]

mod app;
mod palette;
mod panels;
mod tray;
mod util;

use app::PhotoStudio;
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attr: *mut c_void, owner: i32, name: *const u16) -> *mut c_void;
    fn GetLastError() -> u32;
}

const ERROR_ALREADY_EXISTS: u32 = 183;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

//--------------------------------------------------------------- 启动日志
// 为什么非要有它：exe 是 windows 子系统，一旦在启动早期出问题（单实例误判、
// 子进程自杀、OpenGL 建不起来），用户看到的就是"双击没反应"——没有窗口、
// 没有报错、也没有可截图的东西。装进 Program Files 之后安装目录对普通用户
// 是只读的，所以日志必须写在 %LOCALAPPDATA%\PhotoStudio\startup.log。

#[repr(C)]
struct SystemTimeW {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    ms: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(t: *mut SystemTimeW);
}

fn diag_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        let d = PathBuf::from(dir).join("PhotoStudio");
        if std::fs::create_dir_all(&d).is_ok() {
            return Some(d.join("startup.log"));
        }
    }
    // 极端情况（服务账户/无配置目录）退回安装目录，写不进去也不影响启动
    exe_dir().map(|d| d.join("startup.log"))
}

pub fn log(msg: &str) {
    let Some(path) = diag_path() else { return };
    // 超过 128 KB 直接重来，免得日志无限增长
    if std::fs::metadata(&path)
        .map(|m| m.len() > 128 * 1024)
        .unwrap_or(false)
    {
        let _ = std::fs::remove_file(&path);
    }
    let mut t = SystemTimeW {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        ms: 0,
    };
    unsafe { GetLocalTime(&mut t) };
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [{}] {}\n",
        t.year,
        t.month,
        t.day,
        t.hour,
        t.minute,
        t.second,
        t.ms,
        std::process::id(),
        msg
    );
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// 读 PE 头里的机器类型（0x14c = x86，0x8664 = x64）。
///
/// 32 位系统上如果去启动 64 位的兼容 exe，得到的只会是"版本不兼容"；反过来也一样。
/// 所以找兼容包之前先看位数，别把用户推进同一个坑。
fn pe_machine(path: &std::path::Path) -> Option<u16> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut hdr = [0u8; 0x40];
    f.read_exact(&mut hdr).ok()?;
    if &hdr[0..2] != b"MZ" {
        return None;
    }
    let e_lfanew = u32::from_le_bytes([hdr[0x3c], hdr[0x3d], hdr[0x3e], hdr[0x3f]]) as u64;
    f.seek(SeekFrom::Start(e_lfanew)).ok()?;
    let mut pe = [0u8; 6];
    f.read_exact(&mut pe).ok()?;
    if &pe[0..4] != b"PE\0\0" {
        return None;
    }
    Some(u16::from_le_bytes([pe[4], pe[5]]))
}

fn self_machine() -> u16 {
    if cfg!(target_pointer_width = "64") {
        0x8664
    } else {
        0x14c
    }
}

/// 兼容包形态（Mesa 的 DLL 与本 exe 同级）吗？
///
/// 注意 DLL 必须在**同级**：`glutin_wgl_sys` 用 `#[link(name = "opengl32")]` 静态导入，
/// 进程启动时加载器就把 opengl32.dll 解析完了，之后再 `SetDllDirectoryW` 也换不掉
/// （实测无效），所以只能靠"exe 的同级目录"这条唯一可靠路径。
fn bundled_mesa() -> Option<PathBuf> {
    let dir = exe_dir()?;
    let gl = dir.join("opengl32.dll");
    if dir.join("libgallium_wgl.dll").exists()
        && gl.exists()
        && pe_machine(&gl) == Some(self_machine())
    {
        Some(dir)
    } else {
        None
    }
}

/// 找同目录（或上一级的 compat 子目录）里的兼容模式 exe，供启动失败时一键切过去。
fn find_compat_exe() -> Option<PathBuf> {
    let dir = exe_dir()?;
    let me = std::env::current_exe().ok()?;
    for cand in [
        dir.join("compat").join("PhotoStudio.exe"),
        dir.join("..").join("compat").join("PhotoStudio.exe"),
    ] {
        if !cand.exists() {
            continue;
        }
        // 位数不一样就别试了，只会再弹一次"版本不兼容"
        if pe_machine(&cand) != Some(self_machine()) {
            continue;
        }
        // 别把自己又拉起来一次，会无限递归
        let same = std::fs::canonicalize(&cand)
            .map(|c| std::fs::canonicalize(&me).map(|m| m == c).unwrap_or(false))
            .unwrap_or(false);
        if !same {
            return Some(cand);
        }
    }
    None
}

/// 以 `GALLIUM_DRIVER=llvmpipe` 重新拉起自身，成功返回 true（本进程应立即退出）。
///
/// 为什么要重开进程而不是进程内 `set_var`：Mesa 是 MinGW 编译的、走 msvcrt 的
/// `getenv`，读的是 CRT 在进程启动时从 Win32 环境块拷出来的那份副本。实测
/// `SetEnvironmentVariableW` 和 `_putenv` 都改不动它（改完仍然 E_INVALIDARG 静默退出），
/// 唯一可靠的办法就是带着环境变量重新 exec 一次。Chromium 也是这么干的。
///
/// **绝不能 wait 子进程**：父进程此时还持着单实例互斥体，子进程一启动就会把自己
/// 判成"第二个实例"然后自杀；父进程 wait 到的退出码是 0，于是也安静退出。
/// 结果就是双击之后什么都没有 —— 这正是 1.1.0 装完打不开的原因。
fn relaunch_software_gl(extra: &[(&str, &str)]) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut cmd = std::process::Command::new(&exe);
    cmd.env("GALLIUM_DRIVER", "llvmpipe")
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        // 让自己拉起来的这个进程跳过单实例判定（见 already_running）
        .env("PS_RELAUNCH", "1")
        .args(std::env::args_os().skip(1));
    for (k, v) in extra {
        cmd.env(k, v);
    }
    cmd.spawn().is_ok()
}

fn popup_ok(text: &str, caption: &str) {
    let t = wide(OsStr::new(text));
    let c = wide(OsStr::new(caption));
    // MB_OK(0) | MB_ICONERROR(0x10) | MB_SETFOREGROUND(0x10000) | MB_TOPMOST(0x40000)
    unsafe {
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x0005_0010);
    }
}

/// 单实例：靠一个命名互斥体判断。返回 true = 已经有一个实例在跑（并已把它叫到前台）。
///
/// 互斥体句柄故意不关 —— 它的生命周期就等于进程，进程退出时由系统回收。
///
/// 两个坑，都踩过：
/// 1. 由本程序 relaunch 出来的子进程不能参与判定：父进程正持着互斥体，子进程会
///    把自己当成"第二个实例"直接退出 —— 秒退、无窗口、无提示。
/// 2. 判定为"已有实例"却唤不回来时，不能无脑退出。旧实例可能卡在启动早期、
///    或托盘线程没起来、主窗口根本没建，这时退出等于把用户锁在门外。
fn already_running() -> bool {
    let name = wide(OsStr::new("Local\\PhotoStudio-SingleInstance"));
    let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 1, name.as_ptr()) };
    let existed = !handle.is_null() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

    // relaunch 出来的子进程：不看判定结果，但**必须把句柄拿在手里**。
    // 父进程马上要退出，互斥体得由子进程接着守；否则用户下次双击快捷方式时
    // 会看到一个"空"的互斥体，于是又起一个实例 → 两个托盘图标、两份内存。
    if std::env::var_os("PS_RELAUNCH").is_some() {
        log(&format!(
            "relaunch 子进程：跳过单实例判定，持有互斥体={}",
            !handle.is_null()
        ));
        return false;
    }
    if handle.is_null() {
        log("CreateMutexW 失败，按无实例处理");
        return false;
    }
    if !existed {
        log("首个实例，取得互斥体");
        return false;
    }
    // 旧实例可能正在启动、窗口还没建好，给它一点时间再判死
    for i in 0..8 {
        if tray::summon() {
            log(&format!("唤回旧实例成功（第 {} 次尝试）", i + 1));
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    log("旧实例存在但唤不回（没有主窗口），放行本进程");
    false
}

/// `--probe <输出文件>`：只写一行自检结果就退出，不建窗口、不碰 GL。
///
/// 安装脚本在装完之后会拿它验一下"刚装进去的这个 exe 在这台机器上到底能不能跑"：
/// 32 位系统装了 64 位包（系统会报"版本不兼容"）、文件被杀毒软件清零/隔离、
/// 缺依赖…… 这些情况下进程根本进不来，探测文件就写不出来，安装程序当场就能提示，
/// 而不是让用户对着一个系统弹窗猜。
fn probe() -> Option<i32> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).map(|a| a == "--probe") != Some(true) {
        return None;
    }
    let out = args
        .get(2)
        .map(PathBuf::from)
        .or_else(|| exe_dir().map(|d| d.join("probe.txt")));
    let arch = std::env::var("PROCESSOR_ARCHITECTURE").unwrap_or_default();
    // WOW64 下 PROCESSOR_ARCHITECTURE 报的是 x86，真实机器架构在这个变量里
    let real = std::env::var("PROCESSOR_ARCHITEW6432").unwrap_or_else(|_| arch.clone());
    let body = format!(
        "ok\nbits={}\narch={}\nreal_arch={}\nmesa={}\ncompat={}\n",
        usize::BITS,
        arch,
        real,
        bundled_mesa().is_some(),
        find_compat_exe().is_some(),
    );
    if let Some(p) = out {
        let _ = std::fs::write(&p, body);
    }
    Some(0)
}

fn main() {
    if let Some(code) = probe() {
        std::process::exit(code);
    }

    // windows 子系统下 panic 不留任何界面，只能靠日志（否则又是"双击没反应"）
    {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            log(&format!("PANIC: {info}"));
            prev(info);
        }));
    }

    let selftest = std::env::var("PS_SELFTEST").is_ok();
    let mesa = bundled_mesa();
    let compat = find_compat_exe();
    log(&format!(
        "启动 pid={} bits={} exe={:?} args={:?} mesa={} compat={:?} gallium={:?}",
        std::process::id(),
        usize::BITS,
        std::env::current_exe().unwrap_or_default(),
        std::env::args_os().skip(1).collect::<Vec<_>>(),
        mesa.is_some(),
        compat,
        std::env::var("GALLIUM_DRIVER").ok(),
    ));

    // 已经有一个在跑（多半是收在托盘里）→ 把它叫出来，自己退出。
    // 不做这一步的话，每次双击快捷方式都会多挂一个托盘图标。
    if !selftest && already_running() {
        log("已有可用实例，唤回后退出");
        return;
    }

    // 兼容包形态下，Mesa 的驱动选择必须靠环境变量，而环境变量只能靠重启进程带进去。
    if mesa.is_some() && std::env::var_os("GALLIUM_DRIVER").is_none() {
        if relaunch_software_gl(&[]) {
            log("已带 llvmpipe 重新拉起，本进程退出（不等待子进程）");
            return;
        }
        log("relaunch 失败，进程内兜底设 GALLIUM_DRIVER");
        std::env::set_var("GALLIUM_DRIVER", "llvmpipe");
    }

    let icon = util::load_icon();
    let (win_w, win_h) = if selftest {
        (1000.0, 560.0)
    } else {
        (1460.0, 920.0)
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([win_w, win_h])
        .with_title(tray::TITLE);
    if !selftest {
        viewport = viewport.with_min_inner_size([1040.0, 660.0]);
    }
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        // 不记忆窗口位置/大小：宁可每次按默认摆放，也不要在收过托盘、换过显示器
        // 之后把窗口恢复到屏幕外 —— 那会让用户"双击了但什么都没出现"。
        persist_window: false,
        ..Default::default()
    };

    let result = eframe::run_native(
        "PhotoStudio",
        options,
        Box::new(|cc| Ok(Box::new(PhotoStudio::new(cc)))),
    );

    let Err(err) = result else {
        log("run_native 正常退出");
        return;
    };
    log(&format!("run_native 失败: {err}"));

    // 走到这里说明 OpenGL 上下文没建起来 —— 别让用户对着"双击没反应"发呆。
    let compat = find_compat_exe();
    let log_dir = diag_path().and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let log_hint = log_dir
        .as_ref()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "安装目录".to_string());
    let body = format!(
        "PhotoStudio 启动失败\n\n{}\n\n\
         【原因】本机 OpenGL 不可用。常见于：\n\
         · 虚拟机 / 远程桌面 / 云电脑\n\
         · 没装显卡驱动，显示适配器显示为「基本显示适配器」\n\
         · 很老的集成显卡（OpenGL 只有 1.x）",
        err
    );

    let text = if bundled_mesa().is_some() {
        // 已经是兼容包了还起不来，那就是更深的问题，别再说"去装兼容包"
        format!(
            "{body}\n\n\
             【说明】当前已经是兼容模式（纯 CPU 渲染），仍然失败，说明问题不在显卡驱动。\n\
             请把 {log_hint}\\startup.log 和 startup-error.log 发给开发者。\n\n\
             【可以先试】\n\
             1) 确认本目录里 16 个 Mesa DLL 齐全（少了 libgallium_wgl.dll 或 opengl32.dll 就渲染不了）；\n\
             2) 把整个目录拷到别的路径（比如 D:\\Temp）再试，排除权限问题。"
        )
    } else if compat.is_some() {
        format!(
            "{body}\n\n\
             【怎么办】本目录里有兼容模式版本，正在自动用它启动（纯 CPU 渲染，\n\
             界面刷新慢一些，抠图/导出的速度不变）。如果它这次也没起来，\n\
             会把日志写到 {log_hint}。"
        )
    } else if cfg!(target_pointer_width = "32") {
        // 32 位暂时没有可用的纯 CPU 渲染包（Mesa 的 32 位构建在这套导入组合下起不来），
        // 所以别再让用户去找「兼容模式组件」那一项。
        format!(
            "{body}\n\n\
             【怎么办】这台是 32 位系统，需要显卡驱动提供 OpenGL 2.0：\n\
             1) 装一下显卡驱动（虚拟机请打开 3D 加速 / 安装增强工具）后重试；\n\
             2) 没有显卡驱动的 32 位虚拟机：请改用 64 位系统，64 位版本自带纯 CPU 渲染，不挑显卡；\n\
             3) 如果电脑本身是 64 位，直接用安装包里的 64 位版本（安装程序会自动按位数选）。"
        )
    } else {
        format!(
            "{body}\n\n\
             【怎么办】\n\
             1) 重跑安装包，勾上「兼容模式组件」（自带纯 CPU 渲染，不挑显卡）；\n\
             2) 或把本程序放进 compat 兼容包目录，用那里的 exe 启动；\n\
             3) 或者先更新显卡驱动再试 —— 这条最省 CPU。"
        )
    };

    // 日志优先写用户配置目录（Program Files 对普通用户只读），安装目录尽力写一份
    let body_text = format!("{text}\n");
    if let Some(dir) = &log_dir {
        let _ = std::fs::write(dir.join("startup-error.log"), &body_text);
    }
    if let Some(dir) = exe_dir() {
        let _ = std::fs::write(dir.join("startup-error.log"), &body_text);
    }
    eprintln!("{text}");

    if selftest {
        return;
    }

    // 装了兼容包就直接切过去，不再弹窗问一句：用户勾了那一项，就是为了这种机器。
    if let Some(exe) = &compat {
        log(&format!("切兼容包启动: {}", exe.display()));
        let switched = std::process::Command::new(exe)
            .env("PS_SOFTWARE_FALLBACK", "1")
            // 父进程此刻仍持有单实例互斥体，子进程必须跳过判定才活得下来
            .env("PS_RELAUNCH", "1")
            .spawn()
            .is_ok();
        if switched {
            log("兼容包已拉起，主进程退出");
            return;
        }
        log("兼容包 spawn 失败");
    }

    popup_ok(&text, "PhotoStudio 启动失败");
}
