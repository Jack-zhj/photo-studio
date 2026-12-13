/* 从 exe 里取出资源管理器会显示的那个图标，画进 BMP，用来核对图标真的嵌进去了。
 * 用法：iconprobe <exe> <out.bmp>
 */
#include <stdio.h>
#include <windows.h>
#include <shellapi.h>

static void write_bmp(const char *path, const unsigned char *bgra, int w, int h) {
    int row = w * 4;
    int size = row * h;
    BITMAPFILEHEADER fh;
    BITMAPINFOHEADER ih;
    memset(&fh, 0, sizeof fh);
    memset(&ih, 0, sizeof ih);
    fh.bfType = 0x4D42;
    fh.bfOffBits = sizeof fh + sizeof ih;
    fh.bfSize = fh.bfOffBits + size;
    ih.biSize = sizeof ih;
    ih.biWidth = w;
    ih.biHeight = h; /* 正数：自下而上 */
    ih.biPlanes = 1;
    ih.biBitCount = 32;
    FILE *f = fopen(path, "wb");
    if (!f) return;
    fwrite(&fh, sizeof fh, 1, f);
    fwrite(&ih, sizeof ih, 1, f);
    /* 输入是自上而下的 BGRA，BMP 要自下而上 */
    for (int y = h - 1; y >= 0; --y) fwrite(bgra + y * row, row, 1, f);
    fclose(f);
}

int main(int argc, char **argv) {
    if (argc < 3) {
        printf("usage: iconprobe <exe> <out.bmp>\n");
        return 2;
    }
    wchar_t exe[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, argv[1], -1, exe, MAX_PATH);

    HICON large = NULL, small = NULL;
    UINT n = ExtractIconExW(exe, 0, &large, &small, 1);
    printf("icons=%u large=%p small=%p\n", n, (void *)large, (void *)small);
    if (!large) return 1;

    ICONINFO ii;
    if (GetIconInfo(large, &ii)) printf("  size=%ldx%ld\n", GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON));

    int w = GetSystemMetrics(SM_CXICON), h = GetSystemMetrics(SM_CYICON);
    unsigned char *buf = (unsigned char *)calloc(w * h * 4, 1);
    for (int i = 0; i < w * h; ++i) buf[i * 4 + 0] = 0x30, buf[i * 4 + 1] = 0x30, buf[i * 4 + 2] = 0x30, buf[i * 4 + 3] = 0;

    HDC screen = GetDC(NULL);
    HDC dc = CreateCompatibleDC(screen);
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h; /* 自上而下，省得翻转 */
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    void *bits = NULL;
    HBITMAP bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
    HGDIOBJ old = SelectObject(dc, bmp);
    memset(bits, 0x30, w * h * 4);
    DrawIconEx(dc, 0, 0, large, w, h, 0, NULL, DI_NORMAL);
    GdiFlush();
    memcpy(buf, bits, w * h * 4);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);

    write_bmp(argv[2], buf, w, h);
    printf("wrote %s\n", argv[2]);
    return 0;
}
