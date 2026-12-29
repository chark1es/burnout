"""Regenerate the small Android widget fonts and picker artwork with fonttools[woff]."""

from pathlib import Path
from shutil import copyfile

from fontTools import subset
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

ANDROID = Path(__file__).resolve().parents[1]
FONT_SOURCE = ANDROID.parents[1] / "ui/fonts"
MAIN = ANDROID / "src/main"
IRON = "#1A1C22"
LEVELS = ["#DFE2DA", "#E6C767", "#D4873A", "#A23B63", "#34358A"]


def font(resource, family, weight, width, text):
    source = TTFont(FONT_SOURCE / f"{family}.woff2")
    instantiateVariableFont(source, {"wght": weight, "wdth": width}, inplace=True)
    opts = subset.Options()
    opts.hinting = False
    opts.layout_features = []
    opts.name_IDs += [13, 14]
    glyphs = subset.Subsetter(options=opts)
    glyphs.populate(text=text)
    glyphs.subset(source)
    source.flavor = None
    source.save(MAIN / f"res/font/streak_{resource}.ttf")
    license_name = f"{family}-OFL.txt"
    copyfile(FONT_SOURCE / license_name, MAIN / "assets/licenses" / license_name)
    return source


def number(value):
    return f"{value:.2f}".rstrip("0").rstrip(".")


def outlines(face, text, size, baseline):
    # VectorDrawable has no text node. Preserve the same outlines as the live bitmap.
    scale = size / face["head"].unitsPerEm
    glyphs = face.getGlyphSet()
    pen = SVGPathPen(glyphs, ntos=number)
    left = 10
    for char in text:
        name = face.getBestCmap()[ord(char)]
        glyphs[name].draw(TransformPen(pen, (scale, 0, 0, -scale, left, baseline)))
        left += scale * face["hmtx"][name][0]
    return pen.getCommands()


def graph():
    # A seven-day streak ending on Thursday, with today outlined in iron.
    weeks = ["0400230", "2042001", "3001400", "1240102",
             "0403001", "2104010", "0320213", "2142"]
    paths = [""] * len(LEVELS)
    for column, week in enumerate(weeks):
        for row, level in enumerate(week):
            x = number(143.3 + 136 / 7 * column)
            y = number(11.75 + 136 / 7 * row)
            cell = f"M{x},{y}h14q1,0 1,1v14q0,1 -1,1h-14q-1,0 -1,-1v-14q0,-1 1,-1Z"
            paths[int(level)] += cell
    for color, path in zip(LEVELS, paths):
        yield f'    <path android:fillColor="{color}" android:pathData="{path}"/>'
    yield f'    <path android:strokeColor="{IRON}" android:strokeWidth="2" android:pathData="{cell}"/>'


def preview(name, width, message):
    # Match Widgets.draw at 156dp tall with a 10dp RemoteViews inset.
    paths = [
        f'    <path android:fillColor="#ECEEE8" android:pathData="M0,0h{width}v156H0Z"/>',
    ]
    for face, text, size, baseline, color in [
        (digits, "7", 104, 92, IRON),
        (label, "Day streak", 17, 115.5, IRON),
        (status, message, 13, 133.25, "#5A5E66"),
    ]:
        paths.append(f"    <!-- {text} -->")
        paths.append(f'    <path android:fillColor="{color}" android:pathData="{outlines(face, text, size, baseline)}"/>')
    if name == "history":
        paths.extend(graph())
    xml = [
        "<!-- Generated from the UI fonts by tools/widget_resources.py. -->",
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"',
        f'    android:width="{width}dp" android:height="156dp" android:viewportWidth="{width}" android:viewportHeight="156">',
        *paths,
        "</vector>",
    ]
    (MAIN / f"res/drawable/{name}_preview.xml").write_text("\n".join(xml) + "\n")


if __name__ == "__main__":
    (MAIN / "res/font").mkdir(exist_ok=True)
    (MAIN / "assets/licenses").mkdir(exist_ok=True, parents=True)
    digits = font("digits", "anybody", 825, 125, "0123456789")
    label = font("label", "anybody", 740, 100, "Day streak")
    status = font("status", "instrument-sans", 500, 100, "Log a set todayDone today")
    preview("streak", 144, "Log a set today")
    preview("history", 306, "Done today")
