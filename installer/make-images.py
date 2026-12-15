"""Draws Setup's pictures from the app icon in the Midnight theme colours (src/theme.rs).
Run with Pillow installed: python installer/make-images.py  (writes installer/wizard.png and installer/small.png)."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
ICON = Image.open(HERE.parent / "assets" / "dock-dark.png").convert("RGBA")
TOP, BOTTOM = (0x07, 0x0A, 0x10), (0x12, 0x19, 0x26)  # title_top, title_bottom
INK, MUTED, ACCENT, LINE = (0xE4, 0xEA, 0xF3), (0x7B, 0x87, 0x9A), (0x2F, 0xB0, 0x6B), (0x1F, 0x29, 0x38)
FONTS = Path("C:/Windows/Fonts")


def gradient(w, h):
    img = Image.new("RGBA", (w, h))
    d = ImageDraw.Draw(img)
    for y in range(h):
        t = y / (h - 1)
        d.line([(0, y), (w, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM)) + (255,))
    return img


def font(name, size):
    try:
        return ImageFont.truetype(str(FONTS / name), size)
    except OSError:
        return ImageFont.load_default(size)


# Welcome and Finished pages: 164 x 314 at 100%, drawn at 2.5x so it stays sharp at high DPI.
w, h = 410, 785
img = gradient(w, h)
logo = ICON.resize((250, 250), Image.LANCZOS)
img.alpha_composite(logo, ((w - 250) // 2, 150))
d = ImageDraw.Draw(img)
for text, f, y, fill in [("Media Renamer", font("segoeuisl.ttf", 46), 440, INK), ("TV & movie file renamer", font("segoeui.ttf", 24), 505, MUTED)]:
    tw = d.textlength(text, font=f)
    d.text(((w - tw) / 2, y), text, font=f, fill=fill)
d.rounded_rectangle([(w - 160) / 2, 560, (w + 160) / 2, 565], radius=2, fill=ACCENT)
d.line([(w - 2, 0), (w - 2, h)], fill=LINE, width=2)
img.convert("RGB").save(HERE / "wizard.png")

# Top-right picture on the other pages: 55 x 55 at 100%.
ICON.resize((138, 138), Image.LANCZOS).save(HERE / "small.png")
print("wrote wizard.png and small.png")
