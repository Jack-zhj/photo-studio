/* 托盘 / 关闭行为的探针（只用于本机验证，不参与打包）。
 *
 * 用法：
 *   probe status   打印主窗口与托盘隐藏窗口的句柄、可见性
 *   probe close    给主窗口发 WM_CLOSE（等价于点 X）
 *   probe show     给托盘窗口发 WM_APP_TRAY + WM_LBUTTONUP（等价于左键点托盘图标）
 *   probe quit     给托盘窗口发 WM_COMMAND id=2（等价于右键菜单选"退出"）
 */
#include <stdio.h>
#include <string.h>
#include <windows.h>

#define WM_APP_TRAY (0x8000 + 17)
#define WM_LBUTTONUP 0x0202
#define ID_SHOW 1
#define ID_QUIT 2

int main(int argc, char **argv) {
    const wchar_t *title = L"PhotoStudio \u00b7 \u7167\u7247\u7f16\u6392 / \u6362\u80cc\u666f / \u4fee\u56fe";
    const wchar_t *tray_class = L"PhotoStudioTrayWnd";
    const wchar_t *cmd = (argc > 1) ? NULL : L"status";
    wchar_t cmd_buf[32];
    if (argc > 1) {
        mbstowcs(cmd_buf, argv[1], 32);
        cmd = cmd_buf;
    }

    HWND app = FindWindowW(NULL, title);
    HWND tray = FindWindowW(tray_class, NULL);

    if (wcscmp(cmd, L"status") == 0) {
        printf("app_hwnd=%p app_visible=%d tray_hwnd=%p\n",
               (void *)app, app ? IsWindowVisible(app) : -1, (void *)tray);
        return 0;
    }
    if (wcscmp(cmd, L"close") == 0) {
        if (!app) { printf("no app window\n"); return 1; }
        PostMessageW(app, WM_CLOSE, 0, 0);
        printf("posted WM_CLOSE to %p\n", (void *)app);
        return 0;
    }
    if (wcscmp(cmd, L"show") == 0) {
        if (!tray) { printf("no tray window\n"); return 1; }
        PostMessageW(tray, WM_APP_TRAY, 0, WM_LBUTTONUP);
        printf("posted tray click to %p\n", (void *)tray);
        return 0;
    }
    if (wcscmp(cmd, L"quit") == 0) {
        if (!tray) { printf("no tray window\n"); return 1; }
        PostMessageW(tray, WM_COMMAND, ID_QUIT, 0);
        printf("posted tray quit to %p\n", (void *)tray);
        return 0;
    }
    printf("unknown command\n");
    return 2;
}
