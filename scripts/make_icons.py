"""生成 PhotoStudio 的应用图标（纯标准库，不依赖 Pillow）。

**只跑一次**，产物是唯一的图标来源，之后各处只引用、不再重画：

  assets/icons/photostudio.ico    多尺寸（16/24/32/48/64/128/256）
                                  → 编进 exe 资源（exe 图标、窗口/任务栏图标、托盘图标）
                                  → NSIS 安装包图标、快捷方式图标
  assets/icons/photostudio-256.png 窗口图标 / README 配图
  src-tauri/icons/*                老 Tauri 壳还留着的引用，一起更新，免得以后翻出来是旧图

画的是「深色圆角底 + 白色光圈 + 主色圆点」的镜头，16px 下也能认出是个圆形光圈。
"""

import os
import struct
import zlib

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
OUT = os.path.join(ROOT, "assets", "icons")
TAURI = os.path.join(ROOT, "src-tauri", "icons")

BG = (30, 31, 35)        # 深色圆角底
ACCENT = (76, 154, 255)  # 主色
WHITE = (255, 255, 255)

ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]


def rounded_rect_alpha(x, y, w, h, r):
    """返回 0..1 的圆角矩形覆盖率（带 1px 抗锯齿）。"""
    cx, cy = w / 2.0, h / 2.0
    dx = abs(x + 0.5 - cx) - (cx - r)
    dy = abs(y + 0.5 - cy) - (cy - r)
    ax, ay = max(dx, 0.0), max(dy, 0.0)
    d = (ax * ax + ay * ay) ** 0.5 + min(max(dx, dy), 0.0) - r
    return max(0.0, min(1.0, 0.5 - d))


def render(size):
    """画一个圆角底 + 白色光圈 + 主色圆点，像镜头。"""
    r = size * 0.22
    ring_r = size * 0.30
    # 小尺寸下细线会被抹掉，按比例给个下限
    ring_w = max(1.5, size * 0.06)
    dot_r = size * 0.14
    cx = cy = size / 2.0
    rows = []
    for y in range(size):
        row = bytearray()
        for x in range(size):
            a = rounded_rect_alpha(x, y, size, size, r)
            col = BG
            d = ((x + 0.5 - cx) ** 2 + (y + 0.5 - cy) ** 2) ** 0.5
            # 光圈
            if abs(d - ring_r) <= ring_w:
                t = max(0.0, min(1.0, ring_w + 0.5 - abs(d - ring_r)))
                col = tuple(int(col[i] + (WHITE[i] - col[i]) * t) for i in range(3))
            # 中心点
            if d <= dot_r + 0.5:
                t = max(0.0, min(1.0, dot_r + 0.5 - d))
                col = tuple(int(col[i] + (ACCENT[i] - col[i]) * t) for i in range(3))
            row += bytes((col[0], col[1], col[2], int(a * 255)))
        rows.append(bytes(row))
    return rows


def png_bytes(size):
    rows = render(size)
    raw = b"".join(b"\x00" + row for row in rows)

    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def dib_entry(size):
    """单张 32bpp BMP 图标数据（BITMAPINFOHEADER + XOR 位图 + AND 掩码）。"""
    rows = render(size)
    bih = struct.pack(
        "<IiiHHIIiiII",
        40, size, size * 2, 1, 32, 0, size * size * 4, 0, 0, 0, 0,
    )
    xor = bytearray()
    for y in range(size - 1, -1, -1):  # BMP 自下而上，BGRA
        row = rows[y]
        for x in range(size):
            r, g, b, a = row[x * 4 : x * 4 + 4]
            xor += bytes((b, g, r, a))
    mask_stride = ((size + 31) // 32) * 4
    and_mask = bytearray(mask_stride * size)
    for y in range(size):
        row = rows[y]
        for x in range(size):
            # alpha 为 0 的像素在 AND 掩码里置 1（透明），老系统会用它代替 alpha 通道
            if row[x * 4 + 3] == 0:
                and_mask[y * mask_stride + x // 8] |= 0x80 >> (x % 8)
    return bih + bytes(xor) + bytes(and_mask)


def ico_bytes(sizes):
    blobs = [(s, dib_entry(s)) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(blobs))
    offset = 6 + 16 * len(blobs)
    entries = b""
    for size, blob in blobs:
        entries += struct.pack(
            "<BBBBHHII",
            size % 256,   # 256 写成 0
            size % 256,
            0, 0, 1, 32, len(blob), offset,
        )
        offset += len(blob)
    return header + entries + b"".join(b for _, b in blobs)


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)
    print("wrote", os.path.relpath(path, ROOT))


def main():
    # 唯一来源
    write(os.path.join(OUT, "photostudio.ico"), ico_bytes(ICO_SIZES))
    write(os.path.join(OUT, "photostudio-256.png"), png_bytes(256))
    # 老 Tauri 壳的引用，跟着一起更新
    for size, name in [(32, "32x32.png"), (128, "128x128.png"), (256, "128x128@2x.png")]:
        write(os.path.join(TAURI, name), png_bytes(size))
    write(os.path.join(TAURI, "icon.ico"), ico_bytes(ICO_SIZES))


if __name__ == "__main__":
    main()
