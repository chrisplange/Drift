"""Write the website's favicon and logos from the app's own drawing:

    python apps/native/assets/make_icon.py   (first, if the mark changed)
    python website/scripts/make_logo.py

The geometry lives in apps/native/assets/make_icon.py, so the site stays in step with the
app icon. It writes:

- website/public/favicon.svg, logo.svg  the icon (open D on its cream squircle)
- website/public/favicon.ico, icon.png  copies of the app's icon.ico and icon.png
- website/public/logo-mark.svg          the open D alone in `currentColor`
- website/src/assets/wordmark.svg       the wordmark in `currentColor` with its red
                                        i-dot, inlined by the header
"""

import os
import shutil
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
ASSETS = os.path.join(ROOT, "apps", "native", "assets")
sys.path.insert(0, ASSETS)

import make_icon  # noqa: E402


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    print("wrote", os.path.relpath(path, ROOT))


def mark_svg():
    """The open D alone, cropped to it, in `currentColor`."""
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="40 110 60 76">\n'
        + make_icon.d_shapes("currentColor", "currentColor")
        + "</svg>\n"
    )


def main():
    public = os.path.join(ROOT, "website", "public")
    icon = make_icon.icon_svg()
    write(os.path.join(public, "favicon.svg"), icon)
    write(os.path.join(public, "logo.svg"), icon)
    write(os.path.join(public, "logo-mark.svg"), mark_svg())
    for src, dst in (("icon.ico", "favicon.ico"), ("icon.png", "icon.png")):
        shutil.copyfile(os.path.join(ASSETS, src), os.path.join(public, dst))
        print("copied", dst)
    write(
        os.path.join(ROOT, "website", "src", "assets", "wordmark.svg"),
        make_icon.wordmark_svg("currentColor"),
    )


if __name__ == "__main__":
    main()
