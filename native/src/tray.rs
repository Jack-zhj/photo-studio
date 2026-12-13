//! 系统托盘：右下角常驻一个小图标，右键「查看主界面 / 退出」。
//!
//! 只用 user32 / shell32 的原生 API，不引第三方 crate —— 项目要保证 Windows 7
//! 能跑，而带托盘封装的 crate 大多要求更新的系统 API 或更新的 Rust。
//!
//! 结构：一个独立线程里建一个**隐藏的普通窗口**（不是 message-only，否则
//! `SetForegroundWindow` / `TrackPopupMenu` 行为不稳），挂 `Shell_NotifyIconW`，
//! 然后跑自己的消息循环。谁想操作主窗口，就往这个隐藏窗口 PostMessage。
//!
//! 主窗口和托盘之间只通过两个原子标志 + `egui::Context::request_repaint` 通信。

use eframe::egui;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::OnceLock;

type Hwnd = *mut c_void;
type Hicon = *mut c_void;
type Hmenu = *mut c_void;
type Hinst = *mut c_void;
type Hbrush = *mut c_void;
type Hcursor = *mut c_void;

pub const TITLE: &str = "PhotoStudio · 照片编排 / 换背景 / 修图";

const WM_CLOSE: u32 = 0x0010;
const WM_DESTROY: u32 = 0x0002;
const WM_NULL: u32 = 0x0000;
const WM_COMMAND: u32 = 0x0111;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_CONTEXTMENU: u32 = 0x007B;
const WM_APP_TRAY: u32 = 0x8000 + 17;
const WM_APP_BALLOON: u32 = 0x8000 + 18;

const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIM_MODIFY: u32 = 1;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;
const NIF_INFO: u32 = 0x10;
const NIIF_INFO: u32 = 0x01;

const MF_STRING: u32 = 0x0000;
const MF_SEPARATOR: u32 = 0x0800;
const TPM_RETURNCMD: u32 = 0x0100;
const TPM_RIGHTBUTTON: u32 = 0x0002;
const SW_SHOW: i32 = 5;
const IDI_APPLICATION: usize = 32512;

const MENU_SHOW: usize = 1;
const MENU_QUIT: usize = 2;

/// 托盘点了「查看」：主线程该把窗口亮出来
static SHOW: AtomicBool = AtomicBool::new(false);
/// 托盘点了「退出」：主线程该走正常退出流程（关窗口 + 删托盘图标）
static QUIT: AtomicBool = AtomicBool::new(false);
/// 隐藏窗口句柄（跨线程发消息用）
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
/// 主窗口句柄（由托盘线程 FindWindowW 拿到，直接 ShowWindow 更保险）
static APP_HWND: AtomicIsize = AtomicIsize::new(0);
static CTX: OnceLock<egui::Context> = OnceLock::new();
/// 气泡提示只弹一次（第一次收进托盘时告诉用户程序还在）
static BALLOON_DONE: AtomicBool = AtomicBool::new(false);
static BALLOON_TEXT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

#[repr(C)]
struct WndClassW {
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Hinst,
    h_icon: Hicon,
    h_cursor: Hcursor,
    hbr_background: Hbrush,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: Point,
    l_private: u32,
}

#[repr(C)]
struct NotifyIconDataW {
    cb_size: u32,
    hwnd: Hwnd,
    uid: u32,
    uflags: u32,
    ucallback_message: u32,
    hicon: Hicon,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_timeout_or_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: [u8; 16],
    h_balloon_icon: Hicon,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const WndClassW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: Hmenu,
        inst: Hinst,
        param: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> i32;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn LoadIconW(inst: Hinst, name: *const u16) -> Hicon;
    fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    fn GetCursorPos(pt: *mut Point) -> i32;
    fn CreatePopupMenu() -> Hmenu;
    fn AppendMenuW(menu: Hmenu, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(
        menu: Hmenu,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: Hwnd,
        rect: *const c_void,
    ) -> i32;
    fn DestroyMenu(menu: Hmenu) -> i32;
    fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    fn EnumWindows(cb: Option<unsafe extern "system" fn(Hwnd, isize) -> i32>, lp: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    fn GetClassNameW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
    fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(msg: u32, data: *const NotifyIconDataW) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Hinst;
    fn GetCurrentProcessId() -> u32;
}

/// winit 给所有窗口用的类名。我们自己的托盘窗口叫 PhotoStudioTrayWnd。
const WINDOW_CLASS: &str = "Window Class";

/// 枚举窗口的上下文。`pid == 0` 表示不限进程，`title` 为空表示不限标题。
struct FindCtx {
    pid: u32,
    title: Vec<u16>,
    found: Hwnd,
}

unsafe extern "system" fn find_app_cb(hwnd: Hwnd, lp: isize) -> i32 {
    let ctx = &mut *(lp as *mut FindCtx);
    let mut cls = [0u16; 64];
    let n = GetClassNameW(hwnd, cls.as_mut_ptr(), 64);
    let class: Vec<u16> = wide(WINDOW_CLASS);
    if cls[..n.max(0) as usize] != class[..class.len() - 1] {
        return 1;
    }
    if !ctx.title.is_empty() {
        let mut t = [0u16; 256];
        let tn = GetWindowTextW(hwnd, t.as_mut_ptr(), 256);
        // ctx.title 不带结尾 0
        if t[..tn.max(0) as usize] != ctx.title[..] {
            return 1;
        }
    }
    if ctx.pid != 0 {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != ctx.pid {
            return 1;
        }
    }
    ctx.found = hwnd;
    0 // 找到就停
}

fn find_window(pid: u32, title: &str) -> Hwnd {
    let mut ctx = FindCtx {
        pid,
        title: if title.is_empty() {
            Vec::new()
        } else {
            title.encode_utf16().collect()
        },
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(find_app_cb), &mut ctx as *mut FindCtx as isize);
    }
    ctx.found
}

/// 本进程的主窗口（主线程用）。
///
/// **不能按标题找**：托盘那个隐藏窗口的标题和主窗口一模一样，`FindWindowW`
/// 返回哪个取决于 Z 序。撞上托盘窗口时 `ShowWindow` 什么也不会显示，
/// 用户看到的就是"双击了，没反应"。
pub fn app_hwnd() -> Hwnd {
    find_window(unsafe { GetCurrentProcessId() }, "")
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 把字符串写进定长 UTF-16 缓冲（留一位给结尾 0）。
fn fill(buf: &mut [u16], text: &str) {
    for v in buf.iter_mut() {
        *v = 0;
    }
    for (i, ch) in text.encode_utf16().enumerate() {
        if i + 1 >= buf.len() {
            break;
        }
        buf[i] = ch;
    }
}

/// 启动托盘线程。`ctx` 用来在用户点菜单时立刻唤醒界面重绘（隐藏时也能醒）。
pub fn start(ctx: egui::Context) {
    let _ = CTX.set(ctx);
    std::thread::Builder::new()
        .name("tray".into())
        .spawn(|| unsafe { run() })
        .ok();
}

/// 主线程取「查看」请求（取走即清空）。
pub fn take_show() -> bool {
    SHOW.swap(false, Ordering::SeqCst)
}

/// 主线程取「退出」请求（取走即清空）。
pub fn take_quit() -> bool {
    QUIT.swap(false, Ordering::SeqCst)
}

/// 让托盘图标消失（退出前必须调，否则鼠标划过之前会留个僵尸图标）。
pub fn shutdown() {
    let hwnd = TRAY_HWND.swap(0, Ordering::SeqCst) as Hwnd;
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}

/// 把已经在跑的窗口叫到前台。第二次双击 exe 时用（否则会多出一个托盘图标）。
///
/// 跨进程找：类名必须是 winit 的窗口类，标题必须是本程序的主标题 —— 两条都满足
/// 才能排除掉同样叫这个名字的托盘隐藏窗口。
pub fn summon() -> bool {
    unsafe {
        let hwnd = find_window(0, TITLE);
        if hwnd.is_null() {
            return false;
        }
        APP_HWND.store(hwnd as isize, Ordering::SeqCst);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SHOW.store(true, Ordering::SeqCst);
        repaint();
        true
    }
}

/// 第一次收进托盘时弹一个气泡，说明"程序没退出，图标在右下角"。只生效一次。
pub fn balloon_once(text: &str) {
    if BALLOON_DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    let hwnd = TRAY_HWND.load(Ordering::SeqCst) as Hwnd;
    if hwnd.is_null() {
        return;
    }
    if let Ok(mut slot) = BALLOON_TEXT.lock() {
        *slot = text.to_string();
    }
    unsafe {
        PostMessageW(hwnd, WM_APP_BALLOON, 0, 0);
    }
}

fn repaint() {
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

fn request_show() {
    SHOW.store(true, Ordering::SeqCst);
    repaint();
    // 双保险：直接把主窗口 ShowWindow 出来。窗口被隐藏时 winit 不一定还会
    // 派发 redraw，光靠"设置标志 + 重绘"有概率卡住。
    unsafe {
        let mut hwnd = APP_HWND.load(Ordering::SeqCst) as Hwnd;
        if hwnd.is_null() {
            hwnd = app_hwnd();
            if hwnd.is_null() {
                return;
            }
            APP_HWND.store(hwnd as isize, Ordering::SeqCst);
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

fn request_quit() {
    QUIT.store(true, Ordering::SeqCst);
    repaint();
    // 同样双保险：给主窗口发 WM_CLOSE，winit 会当成"用户点了关闭"。
    // 主线程看到 QUIT 标志后会放行关闭，不会再收进托盘。
    unsafe {
        let mut hwnd = APP_HWND.load(Ordering::SeqCst) as Hwnd;
        if hwnd.is_null() {
            hwnd = app_hwnd();
            if hwnd.is_null() {
                return;
            }
            APP_HWND.store(hwnd as isize, Ordering::SeqCst);
        }
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

unsafe fn popup_menu(hwnd: Hwnd) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let show = wide("查看主界面");
    let quit = wide("退出 PhotoStudio");
    AppendMenuW(menu, MF_STRING, MENU_SHOW, show.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(menu, MF_STRING, MENU_QUIT, quit.as_ptr());

    let mut pt = Point { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    // 不抢前台的话，菜单点外面不会消失（微软文档里也要求先设置前台窗口）
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    PostMessageW(hwnd, WM_NULL, 0, 0);

    match cmd as usize {
        MENU_SHOW => request_show(),
        MENU_QUIT => request_quit(),
        _ => {}
    }
}

unsafe fn notify_data(hwnd: Hwnd) -> NotifyIconDataW {
    let hinst = GetModuleHandleW(std::ptr::null());
    // 资源 ID 1 就是 build.rs 编进去的那个图标组；取不到再退回系统默认图标
    let mut icon = LoadIconW(hinst, 1 as *const u16);
    if icon.is_null() {
        icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION as *const u16);
    }
    let mut tip = [0u16; 128];
    for (i, ch) in "PhotoStudio · 左键打开，右键菜单".encode_utf16().enumerate() {
        if i + 1 >= tip.len() {
            break;
        }
        tip[i] = ch;
    }
    NotifyIconDataW {
        cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
        hwnd,
        uid: 1,
        uflags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        ucallback_message: WM_APP_TRAY,
        hicon: icon,
        sz_tip: tip,
        dw_state: 0,
        dw_state_mask: 0,
        sz_info: [0; 256],
        u_timeout_or_version: 0,
        sz_info_title: [0; 64],
        dw_info_flags: 0,
        guid_item: [0; 16],
        h_balloon_icon: std::ptr::null_mut(),
    }
}

unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_APP_TRAY => {
            // 回调消息在 lParam 的低 16 位
            match (lp as u32) & 0xFFFF {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => request_show(),
                WM_RBUTTONUP | WM_CONTEXTMENU => popup_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_APP_BALLOON => {
            let text = BALLOON_TEXT
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            let mut data = notify_data(hwnd);
            data.uflags = NIF_INFO;
            data.dw_info_flags = NIIF_INFO;
            data.u_timeout_or_version = 8000;
            fill(&mut data.sz_info_title, "PhotoStudio");
            fill(&mut data.sz_info, &text);
            Shell_NotifyIconW(NIM_MODIFY, &data);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        // TrackPopupMenu 用 TPM_RETURNCMD 直接拿返回值，正常不会走 WM_COMMAND；
        // 但菜单被别的窗口抢了焦点时可能返回 0，退回命令消息这条路更保险。
        WM_COMMAND => {
            match wp & 0xFFFF {
                MENU_SHOW => request_show(),
                MENU_QUIT => request_quit(),
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            let data = notify_data(hwnd);
            Shell_NotifyIconW(NIM_DELETE, &data);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn run() {
    let hinst = GetModuleHandleW(std::ptr::null());
    let class_name = wide("PhotoStudioTrayWnd");
    let class = WndClassW {
        style: 0,
        lpfn_wnd_proc: Some(wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: hinst,
        h_icon: std::ptr::null_mut(),
        h_cursor: std::ptr::null_mut(),
        hbr_background: std::ptr::null_mut(),
        lpsz_menu_name: std::ptr::null(),
        lpsz_class_name: class_name.as_ptr(),
    };
    RegisterClassW(&class);

    // 隐藏的普通窗口：WS_POPUP(0x80000000) 不带边框和任务栏按钮，
    // WS_EX_TOOLWINDOW 保证它不会出现在 Alt+Tab / 任务栏里。
    let title = wide(TITLE);
    let hwnd = CreateWindowExW(
        0x0000_0080, // WS_EX_TOOLWINDOW
        class_name.as_ptr(),
        title.as_ptr(),
        0x8000_0000,
        0,
        0,
        0,
        0,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        hinst,
        std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        return;
    }

    let data = notify_data(hwnd);
    if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
        // 托盘区加不上（被系统策略禁掉等）：不留窗口，直接收摊
        DestroyWindow(hwnd);
        return;
    }
    TRAY_HWND.store(hwnd as isize, Ordering::SeqCst);

    let mut msg: Msg = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    TRAY_HWND.store(0, Ordering::SeqCst);
}
