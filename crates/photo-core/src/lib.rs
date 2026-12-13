//! PhotoStudio 图像算法内核。
//!
//! 这一层不依赖任何 GUI 或 IPC 框架，被两个外壳共用：
//! - `src-tauri`：WebView 外壳（Windows 10+）
//! - `native`：原生 egui 外壳（Windows 7 SP1+，单 exe）
//!
//! 所有函数都是纯同步的，调用方负责放到后台线程里跑。

pub mod imaging;
