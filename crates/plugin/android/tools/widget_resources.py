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
INK = "@color/widget_ink"
LEVELS = ["@color/widget_well", *[f"@color/widget_a{n}" for n in range(1, 5)]]


def font(resource, family, weight, text):
    source = TTFont(FONT_SOURCE / f"{family}.woff2")
    instantiateVariableFont(source, {"wght": weight}, inplace=True, updateFontNames=True)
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
    # A seven-day streak ending on Thursday, with today outlined in ink.
    weeks = ["0400230", "2042001", "3001400", "1240102",
             "0403001", "2104010", "0320213", "2142"]
    paths = [""] * len(LEVELS)
    for column, week in enumerate(weeks):
        for row, level in enumerate(week):
            x = number(143.3 + 136 / 7 * column)
            y = number(11.75 + 136 / 7 * row)
            cell = f"M{x},{y}m2,0h10q3,0 3,3v10q0,3 -3,3h-10q-3,0 -3,-3v-10q0,-3 3,-3Z"
            paths[int(level)] += cell
    for color, path in zip(LEVELS, paths):
        yield f'    <path android:fillColor="{color}" android:pathData="{path}"/>'
    yield f'    <path android:strokeColor="{INK}" android:strokeWidth="2" android:pathData="{cell}"/>'


def preview(name, width, message):
    # Match Widgets.draw at 156dp tall with a 10dp RemoteViews inset.
    paths = [
        f'    <path android:fillColor="@color/widget_ground" android:pathData="M0,0h{width}v156H0Z"/>',
    ]
    for face, text, size, baseline, color in [
        (digits, "7", 104, 92, INK),
        (label, "Day streak", 17, 115.5, INK),
        (status, message, 13, 133.25, "@color/widget_secondary"),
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
    digits = font("digits", "gabarito", 800, "0123456789")
    label = font("label", "gabarito", 700, "Day streak")
    status = font("status", "hanken-grotesk", 500, "Log a set todayDone today")
    preview("streak", 144, "Log a set today")
    preview("history", 306, "Done today")
