PhotoStudio 1.0.0 — 兼容模式说明
=================================

这个目录里除了 PhotoStudio.exe，还多了 16 个 DLL，它们是 Mesa 3D 的
纯 CPU 软件渲染实现（llvmpipe）。

【什么时候用这个目录】
  · 双击同级的 PhotoStudio.exe 没有任何窗口、只生成了一个 startup-error.log，
    内容是 "egui_glow requires opengl 2.0+"；
  · 或者你用的是虚拟机、远程桌面、Windows 自带的"基本显示适配器"、
    很老的集成显卡（Intel GMA 时代）、服务器版系统没装显卡驱动。

  换句话说：界面上不去 = 用这个目录。界面正常 = 用上级目录那个 4.5MB 的单文件，
  它走显卡硬件加速，处理大图快得多。

【怎么用】
  直接双击本目录下的 PhotoStudio.exe 即可，不需要安装、不需要装运行库、
  不需要设置任何环境变量或快捷方式参数。程序发现同目录有 Mesa 的 DLL 时，会自动
  切到软件渲染模式（内部会带着 GALLIUM_DRIVER=llvmpipe 重新拉起自己一次，
  所以任务管理器里可能短暂出现两个进程，属正常现象）。

【代价】
  · 占用空间大：约 181 MB（大头是 libLLVM-23.dll，152 MB）；
  · 慢：所有像素都靠 CPU 画。打开 1200 万像素的图、拖滑块时会有可感知的延迟，
    导出时间大约是硬件加速的 3~6 倍；
  · 抠图、修图、拼接这些图像算法的速度不受影响（本来就是 CPU + 多线程算的），
    只有预览画面的刷新变慢。

【已知限制】
  · 仅 64 位。32 位 Windows 7 请用 32 位构建（make ARCH=x86）；
  · Win7 需要 SP1；Win8 / Win10 / Win11 无需任何额外组件；
  · 如果双击后出现 "startup-error.log"，把里面的内容发我，说明连软件渲染也起不来。

【第三方组件】
  本目录的 DLL 来自 MSYS2 的 mingw-w64 运行时与 Mesa 3D：
    · Mesa 3D —— MIT 许可（部分 SGI 免费许可）
    · LLVM —— Apache-2.0 WITH LLVM-exception
    · MinGW-w64 运行时（libstdc++-6 / libgcc_s_seh-1 / libwinpthread-1）—— GPL-3.0 WITH GCC-exception
    · libxml2 —— MIT；zlib / libz —— zlib 许可；libiconv / libintl / libtre —— LGPL-2.1
  以上组件均以动态链接方式调用，未修改其源码。
