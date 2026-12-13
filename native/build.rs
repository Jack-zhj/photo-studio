use std::path::{Path, PathBuf};
use std::process::Command;

/// 把 assets/icons/photostudio.ico 编进 exe 资源，资源 ID = 1。
///
/// 有了它才能同时拿到三处的图标：
///   - 资源管理器里 exe 的图标（第一个图标组就是文件图标）
///   - 快捷方式的图标（.lnk 不指定 IconLocation 时用目标的图标）
///   - 托盘图标（`LoadIconW(hinst, MAKEINTRESOURCE(1))`，不用再从文件读）
///
/// 32 位 / 64 位各编一次：资源对象里的机器类型必须和目标一致，所以 windres 也要挑
/// 对应的那一套（i686 用 mingw32 的 windres，x86_64 用 mingw64 的），并用 `-F` 明写
/// 输出格式，免得 64 位 windres 往 32 位链接里塞 64 位对象（链接会报 machine type 冲突）。
fn main() {
    println!("cargo:rerun-if-changed=../assets/icons/photostudio.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=TARGET");

    let target = std::env::var("TARGET").unwrap_or_default();
    let x86 = target.starts_with("i686");

    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = root.join("../assets/icons/photostudio.ico");
    if !ico.exists() {
        println!(
            "cargo:warning=缺少 {}（跑一次 python scripts/make_icons.py 生成）",
            ico.display()
        );
        return;
    }

    let Some(windres) = find_windres(x86) else {
        // 没有 windres 也能编出能跑的 exe，只是文件图标是默认的
        println!("cargo:warning=找不到 windres，跳过 exe 图标");
        return;
    };

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc = out.join("app.rc");
    // RC 里路径要正斜杠，反斜杠会被当转义
    let ico_slashed = ico.to_string_lossy().replace('\\', "/");
    std::fs::write(&rc, format!("1 ICON \"{ico_slashed}\"\n")).unwrap();

    let obj = out.join("app.res.o");
    let format = if x86 { "pe-i386" } else { "pe-x86-64" };
    let status = Command::new(&windres)
        .arg("-O")
        .arg("coff")
        .arg("-F")
        .arg(format)
        .arg("-o")
        .arg(&obj)
        .arg(&rc)
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg={}", obj.display());
        }
        Ok(s) => println!("cargo:warning=windres 失败（{s}），exe 不带图标"),
        Err(e) => println!("cargo:warning=windres 起不来（{e}），exe 不带图标"),
    }
}

/// 找当前目标架构对应的 windres：先专用名字，再 MSYS2 的常规安装位置，最后问同目录的 gcc。
fn find_windres(x86: bool) -> Option<PathBuf> {
    let named = if x86 {
        "i686-w64-mingw32-windres"
    } else {
        "x86_64-w64-mingw32-windres"
    };
    let candidates: [&str; 4] = if x86 {
        [
            r"C:\msys64\mingw32\bin\windres.exe",
            r"C:\msys64\mingw32\bin\i686-w64-mingw32-windres.exe",
            r"C:\mingw32\bin\windres.exe",
            r"C:\Program Files\mingw32\bin\windres.exe",
        ]
    } else {
        [
            r"C:\msys64\mingw64\bin\windres.exe",
            r"C:\msys64\mingw64\bin\x86_64-w64-mingw32-windres.exe",
            r"C:\mingw64\bin\windres.exe",
            r"C:\Program Files\mingw64\bin\windres.exe",
        ]
    };

    for name in [named, "windres"] {
        if Command::new(name).arg("--version").output().is_ok() {
            // PATH 里的 windres 可能是另一套架构的，但配了 -F 输出格式就能用
            return Some(PathBuf::from(name));
        }
    }
    for c in candidates {
        let p = Path::new(c);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    // gcc 知道自己那一套工具的路径
    let gcc = if x86 {
        r"C:\msys64\mingw32\bin\gcc.exe"
    } else {
        r"C:\msys64\mingw64\bin\gcc.exe"
    };
    let out = Command::new(gcc)
        .args(["-print-prog-name=windres"])
        .output()
        .ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let p = Path::new(&path);
    if p.exists() {
        Some(p.to_path_buf())
    } else {
        None
    }
}
