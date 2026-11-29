"""生成 mdv 的应用图标。

设计意图：文字行 + 末尾一个琥珀色光标。
光是"文档"太普通；那个光标才是这个软件的独特之处 ——
它表示「这份报告正在被写」，也就是 mdv 存在的理由。

分级画法（关键）：
  16/24/32px 用简化版（两条 + 光标），因为三条细条在这个尺寸下必然糊成一片；
  48px 以上用完整版（三条），细节才撑得开。

输出（assets/）：
  icon-512.png       README / 发布页用
  icon-256.png       中间尺寸
  icon.ico           嵌入 exe；手工拼装的多帧容器，不同尺寸用不同画作
  icon-rgba.bin      64x64 原始 RGBA，运行时给窗口图标（免 PNG 解码依赖）
"""

import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

# 调色板取自应用主题（web/style.css）
BG_TOP = (0x1E, 0x22, 0x2A)
BG_BOTTOM = (0x12, 0x14, 0x1A)
BAR = (0xE6, 0xEB, 0xF3)
ACCENT = (0xFF, 0xB4, 0x54)

OUT = Path(__file__).resolve().parent
S = 4                 # 超采样倍数
BASE = 1024
N = BASE * S


def squircle_mask(size: int, radius_ratio: float = 0.226) -> Image.Image:
    m = Image.new("L", (size, size), 0)
    d = ImageDraw.Draw(m)
    d.rounded_rectangle([0, 0, size - 1, size - 1], radius=int(size * radius_ratio), fill=255)
    return m


def vertical_gradient(size: int, top, bottom) -> Image.Image:
    t = np.linspace(0.0, 1.0, size, dtype=np.float32)[:, None]
    rows = [(c0 + (c1 - c0) * t).astype(np.uint8) for c0, c1 in zip(top, bottom)]
    arr = np.stack(rows, axis=2)
    arr = np.repeat(arr, size, axis=1)
    return Image.fromarray(arr, mode="RGB")


def render(compact: bool) -> Image.Image:
    """画一张 1024 的主图。compact=True 时用简化版（少一条、更粗）。"""
    canvas = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    canvas.paste(vertical_gradient(N, BG_TOP, BG_BOTTOM).convert("RGBA"), (0, 0), squircle_mask(N))

    d = ImageDraw.Draw(canvas, "RGBA")
    d.rounded_rectangle(
        [0, 0, N - 1, N - 1],
        radius=int(N * 0.226),
        outline=(255, 255, 255, 26),
        width=int(3 * S),
    )

    if compact:
        bar_h, widths, ys = 132 * S, [500, 340], [352 * S, 552 * S]
        caret_x_off, caret_w = 340 + 46, 64
        caret_y0, caret_h = 530, 176
    else:
        bar_h, widths, ys = 104 * S, [500, 420, 320], [306 * S, 452 * S, 598 * S]
        caret_x_off, caret_w = 320 + 40, 58
        caret_y0, caret_h = 580, 146

    left = N // 2 - int(500 * S / 2)
    for w, y in zip(widths, ys):
        d.rounded_rectangle(
            [left, y, left + int(w * S), y + bar_h],
            radius=bar_h // 2,
            fill=BAR + (255,),
        )

    caret_x = left + int(caret_x_off * S)
    caret_y1 = int(caret_y0 * S) + int(caret_h * S)

    glow = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    ImageDraw.Draw(glow).rounded_rectangle(
        [caret_x, int(caret_y0 * S), caret_x + caret_w * S, caret_y1],
        radius=caret_w * S // 2,
        fill=ACCENT + (150,),
    )
    canvas = Image.alpha_composite(canvas, glow.filter(ImageFilter.GaussianBlur(radius=34 * S)))

    ImageDraw.Draw(canvas, "RGBA").rounded_rectangle(
        [caret_x, int(caret_y0 * S), caret_x + caret_w * S, caret_y1],
        radius=caret_w * S // 2,
        fill=ACCENT + (255,),
    )

    return canvas.resize((BASE, BASE), Image.LANCZOS)


def png_bytes(img: Image.Image, size: int) -> bytes:
    import io

    buf = io.BytesIO()
    img.resize((size, size), Image.LANCZOS).save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def write_ico(path: Path, frames: list[tuple[int, Image.Image]]) -> None:
    """手工拼 ICO 容器：每帧用自己的画作（Pillow 的 sizes= 只会重采样同一张）。"""
    blobs = [(size, png_bytes(img, size)) for size, img in frames]
    header = struct.pack("<HHH", 0, 1, len(blobs))
    offset = len(header) + 16 * len(blobs)
    entries, payload = b"", b""
    for size, blob in blobs:
        dim = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
        payload += blob
    path.write_bytes(header + entries + payload)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)

    full = render(compact=False)
    small = render(compact=True)

    full.resize((512, 512), Image.LANCZOS).save(OUT / "icon-512.png")
    full.resize((256, 256), Image.LANCZOS).save(OUT / "icon-256.png")

    write_ico(
        OUT / "icon.ico",
        [
            (16, small), (24, small), (32, small),
            (48, full), (64, full), (128, full), (256, full),
        ],
    )

    # 窗口图标：Windows 标题栏 16px、任务栏 24–32px，用简化版 64 作源最稳
    (OUT / "icon-rgba.bin").write_bytes(small.resize((64, 64), Image.LANCZOS).tobytes())

    for name in ("icon-512.png", "icon-256.png", "icon.ico", "icon-rgba.bin"):
        p = OUT / name
        print(f"{name:16} {p.stat().st_size / 1024:8.1f} KB")


if __name__ == "__main__":
    main()
