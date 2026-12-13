/* 枚举某个进程的所有顶层窗口（只用于本机验证，不参与打包）。
 *
 * 为什么需要它：主窗口和托盘隐藏窗口标题相同，FindWindow 按标题找会撞车，
 * 分不清"窗口真的出来了"还是"只找到托盘窗口"。
 *
 * 用法： enumwin <pid>
 */
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

struct ctx {
    DWORD pid;
    int count;
};

BOOL CALLBACK cb(HWND h, LPARAM p) {
    struct ctx *c = (struct ctx *)p;
    DWORD pid = 0;
    GetWindowThreadProcessId(h, &pid);
    if (pid != c->pid) {
        return TRUE;
    }
    wchar_t cls[128] = {0};
    wchar_t ttl[256] = {0};
    GetClassNameW(h, cls, 128);
    GetWindowTextW(h, ttl, 256);
    RECT r = {0, 0, 0, 0};
    GetWindowRect(h, &r);
    printf("hwnd=%p vis=%d cls=%ls title_len=%d rect=%d,%d,%d,%d\n",
           (void *)h, IsWindowVisible(h) ? 1 : 0, cls,
           (int)wcslen(ttl), (int)r.left, (int)r.top, (int)r.right, (int)r.bottom);
    c->count++;
    return TRUE;
}

int main(int argc, char **argv) {
    if (argc < 2) {
        printf("usage: enumwin <pid>\n");
        return 2;
    }
    struct ctx c = {(DWORD)atoi(argv[1]), 0};
    EnumWindows(cb, (LPARAM)&c);
    printf("total=%d\n", c.count);
    return 0;
}
