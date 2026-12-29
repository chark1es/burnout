package dev.spwnd.burnout.plugin

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.res.Configuration
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Path
import android.graphics.drawable.BitmapDrawable
import android.os.Bundle
import android.os.Parcel
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.RemoteViews
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.time.LocalDate
import java.util.concurrent.FutureTask
import kotlin.math.roundToInt
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.xmlpull.v1.XmlPullParser

class WidgetRenderingTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private val metrics = context.resources.displayMetrics
    private val prefs = context.getSharedPreferences("burnout_widget", 0)
    private val today = LocalDate.of(2026, 1, 15) // Thursday, row 3 or 4 depending on week start.
    private val small = StreakWidget::class.java
    private val wide = HistoryWidget::class.java

    private data class Case(
        val name: String, val count: Int, val done: Boolean, val sunday: Boolean = false,
        val daysSinceLast: Long = if (done) 0 else 1
    )
    private data class Size(val width: Int, val height: Int) {
        fun options() = Bundle().apply {
            putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, width)
            putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, width)
            putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, height)
            putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, height)
        }
    }

    // Read the actual provider declarations. This also checks manifest registration.
    private fun sizes(provider: Class<out StreakWidget>): List<Size> {
        val pm = context.packageManager
        val info = pm.getReceiverInfo(ComponentName(context, provider), PackageManager.GET_META_DATA)
        val xml = requireNotNull(info.loadXmlMetaData(pm, AppWidgetManager.META_DATA_APPWIDGET_PROVIDER))
        return xml.use {
            // Binary XML reports START_DOCUMENT first, which nextTag() rejects.
            do {
                val event = it.next()
                check(event != XmlPullParser.END_DOCUMENT) { "Empty provider XML" }
            } while (event != XmlPullParser.START_TAG)
            fun dp(attr: Int): Int {
                val values = context.resources.obtainAttributes(xml, intArrayOf(attr))
                val value = values.getDimension(0, 0f)
                values.recycle()
                check(value > 0)
                return (value / metrics.density).roundToInt()
            }
            listOf(
                Size(dp(android.R.attr.minWidth), dp(android.R.attr.minHeight)),
                Size(dp(android.R.attr.minResizeWidth), dp(android.R.attr.minResizeHeight)),
                Size(500, 205) // Full bitmap cap including the 10dp inset.
            )
        }
    }

    private fun snapshot(case: Case): String? {
        if (case.name == "empty") return null
        val expired = case.name == "expired"
        val generated = if (expired) today.minusDays(15) else today
        val last = if (expired) generated else generated.minusDays(case.daysSinceLast)
        val dueOn = last.plusDays(3) // Two rest days, then a workout is due.
        val count = if (expired) 9 else case.count
        val days = JSONObject()
        for (i in 0..181) {
            val day = generated.minusDays(i.toLong())
            val age = last.toEpochDay() - day.toEpochDay()
            if (age in 0 until count.toLong() || (age >= count + 2 && (i * 5 % 13) < 6)) {
                days.put(day.toString(), i % 4 + 1)
            }
        }
        val streak = JSONObject()
        for (i in -1..14) {
            val day = generated.plusDays(i.toLong())
            val n = if (day <= dueOn) count else 0
            val done = days.has(day.toString())
            val entry = JSONObject().put("n", n).put("done", done)
            if (case.name != "legacy") entry.put("due", !done && n > 0 && day == dueOn)
            streak.put(day.toString(), entry)
        }
        return JSONObject().put("v", 1).put("days", days).put("streak_by_day", streak)
            .put("generated_for", generated.toString())
            .put("week_start", if (case.sunday) "sunday" else "monday").toString()
    }

    // Exercise serialization of bitmap actions, resource IDs and the tap intent.
    private fun transported(views: RemoteViews): RemoteViews {
        val parcel = Parcel.obtain()
        return try {
            views.writeToParcel(parcel, 0)
            parcel.setDataPosition(0)
            RemoteViews.CREATOR.createFromParcel(parcel)
        } finally {
            parcel.recycle()
        }
    }

    private fun px(dp: Int) = (dp * metrics.density).roundToInt()

    private fun <T> onMainThread(action: () -> T): T {
        // Propagate view exceptions and assertion failures to the test runner.
        val task = FutureTask { action() }
        instrumentation.runOnMainSync(task)
        return task.get()
    }

    private fun render(renderer: Widgets.Renderer, case: Case, provider: Class<out StreakWidget>, size: Size): Bitmap {
        val label = "${case.name} ${provider.simpleName} $size"
        val views = transported(renderer.views(provider, size.options()))
        val result = onMainThread {
            val root = views.apply(context, FrameLayout(context))
            val width = px(size.width)
            val height = px(size.height)
            fun exact(value: Int) = View.MeasureSpec.makeMeasureSpec(value, View.MeasureSpec.EXACTLY)
            root.measure(exact(width), exact(height))
            root.layout(0, 0, width, height)
            val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            root.draw(Canvas(bitmap))
            val empty = root.findViewById<TextView>(R.id.empty)
            val image = root.findViewById<ImageView>(R.id.content)
            assertTrue("$label missing tap intent", root.hasOnClickListeners())
            if (case.name == "empty") {
                assertEquals(label, View.GONE, image.visibility)
                assertEquals(label, View.VISIBLE, empty.visibility)
                assertEquals(label, "Tap to log a set", empty.contentDescription.toString())
                assertTrue("$label clipped prompt", empty.layout.height <= empty.height)
            } else {
                assertEquals(label, View.GONE, empty.visibility)
                assertEquals(label, View.VISIBLE, image.visibility)
                val status = when {
                    case.count == 0 -> "Tap to log a set"
                    case.done -> "Done today"
                    case.name == "due" || case.name == "legacy" -> "Log a set today"
                    else -> "Resting is fine"
                }
                assertEquals(label, "${case.count} day streak. $status.", image.contentDescription.toString())
                // The image is the only bitmap sent by this RemoteViews.
                val content = (image.drawable as BitmapDrawable).bitmap
                val limit = 6L * metrics.widthPixels * metrics.heightPixels
                assertTrue("$label exceeds $limit bytes", content.allocationByteCount <= limit)
                if (provider == wide) checkToday(content, case, label)
            }
            bitmap
        }
        // Inspect the host's pixels too. A graph or an opaque background alone cannot pass.
        val width = result.width / 3
        val height = if (case.name == "empty") result.height else result.height / 2
        val pixels = IntArray(width * height)
        result.getPixels(pixels, 0, width, 0, 0, width, height)
        assertTrue("$label blank text", pixels.count(::isInk) > 20)
        return result
    }

    private fun isInk(color: Int) = Color.alpha(color) > 150 &&
        Color.red(color) > 225 && Color.green(color) > 225 && Color.blue(color) > 225

    private fun checkToday(bitmap: Bitmap, case: Case, label: String) {
        // These sizes all fit seven full rows. Check the fill and all four edges
        // of the rightmost Thursday, distinguishing the white outline from translucent fills.
        val pitch = bitmap.height / 7f
        val x = (bitmap.width - pitch / 2).toInt()
        val y = ((if (case.sunday) 4.5f else 3.5f) * pitch).toInt()
        val fill = Color.argb(if (case.done) 92 else 38, 255, 255, 255)
        assertEquals("$label today's fill", fill, bitmap.getPixel(x, y))
        val radius = (pitch / 2).roundToInt()
        for ((dx, dy) in listOf(-1 to 0, 1 to 0, 0 to -1, 0 to 1)) {
            assertTrue("$label missing outline ($dx, $dy)", (1..radius).any { offset ->
                isInk(bitmap.getPixel(x + dx * offset, y + dy * offset))
            })
        }
    }

    private fun save(name: String, first: Bitmap, second: Bitmap) {
        // A home-screen host supplies the wallpaper, outer spacing and corner mask.
        val gap = px(16)
        val radius = px(20).toFloat()
        val sheet = Bitmap.createBitmap(maxOf(first.width, second.width) + 2 * gap,
            first.height + second.height + 3 * gap, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(sheet)
        canvas.drawColor(Color.rgb(54, 63, 72))
        var y = gap
        for (bitmap in listOf(first, second)) {
            canvas.save()
            canvas.translate(gap.toFloat(), y.toFloat())
            canvas.clipPath(Path().apply {
                addRoundRect(0f, 0f, bitmap.width.toFloat(), bitmap.height.toFloat(), radius, radius, Path.Direction.CW)
            })
            canvas.drawBitmap(bitmap, 0f, 0f, null)
            canvas.restore()
            y += bitmap.height + gap
        }
        File(context.filesDir, "$name.png").outputStream().use {
            check(sheet.compress(Bitmap.CompressFormat.PNG, 100, it))
        }
    }

    @Test
    fun graphUsesTheSystemPalette() {
        check(prefs.edit().putString("snapshot", snapshot(Case("done", 7, true))).commit())
        for (darkMode in listOf(false, true)) {
            val config = Configuration(context.resources.configuration)
            val mask = if (darkMode) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
            config.uiMode = (config.uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or mask
            val themed = context.createConfigurationContext(config)
            val views = transported(Widgets.Renderer(themed, today).views(wide, Size(306, 156).options()))
            onMainThread {
                val root = views.apply(themed, FrameLayout(themed))
                val graph = (root.findViewById<ImageView>(R.id.content).drawable as BitmapDrawable).bitmap
                val pixels = IntArray(graph.width * graph.height)
                graph.getPixels(pixels, 0, graph.width, 0, 0, graph.width, graph.height)
                for (alpha in listOf(38, 92, 148, 204, 255)) {
                    assertTrue("missing white cell with opacity $alpha", Color.argb(alpha, 255, 255, 255) in pixels)
                }
                val panel = Bitmap.createBitmap(306, 156, Bitmap.Config.ARGB_8888)
                val background = requireNotNull(themed.getDrawable(R.drawable.widget_panel))
                background.setBounds(0, 0, panel.width, panel.height)
                background.draw(Canvas(panel))
                val base = (if (darkMode) 0xC23A08 else 0xD43E08) or Color.BLACK
                assertEquals("panel", base, panel.getPixel(153, 15))
                assertTrue("missing glow", Color.green(panel.getPixel(153, 153)) > Color.green(base) + 30)
            }
        }
    }

    @Test
    fun clearingSnapshotResetsReusedViews() {
        check(prefs.edit().putString("snapshot", snapshot(Case("done", 7, true))).commit())
        val populated = Widgets.Renderer(context, today)
        check(prefs.edit().remove("snapshot").commit())
        val cleared = Widgets.Renderer(context, today)
        for (provider in listOf(small, wide)) {
            val options = sizes(provider).first().options()
            val initial = transported(populated.views(provider, options))
            val update = transported(cleared.views(provider, options))
            onMainThread {
                val root = initial.apply(context, FrameLayout(context))
                val image = root.findViewById<ImageView>(R.id.content)
                assertEquals(View.VISIBLE, image.visibility)
                update.reapply(context, root)
                assertEquals(View.GONE, image.visibility)
                assertEquals(View.VISIBLE, root.findViewById<TextView>(R.id.empty).visibility)
                assertTrue("stale streak bitmap", image.drawable == null)
            }
        }
    }

    @Test
    fun renderBothProviders() {
        val sizes = sizes(small).zip(sizes(wide))
        val cases = listOf(Case("empty", 0, false), Case("done", 7, true), Case("pending", 7, false, true),
            Case("rest", 7, false, daysSinceLast = 2), Case("due", 7, false, daysSinceLast = 3),
            Case("legacy", 7, false),
            Case("digits", 123, true), Case("expired", 0, false))
        for (case in cases) {
            check(prefs.edit().putString("snapshot", snapshot(case)).commit())
            val renderer = Widgets.Renderer(context, today)
            for ((index, pair) in sizes.withIndex()) {
                val first = render(renderer, case, small, pair.first)
                val second = render(renderer, case, wide, pair.second)
                if (index == 0) save("widgets-${case.name}", first, second)
            }
            if (case.name == "done") {
                save("13-widgets", render(renderer, case, small, Size(144, 156)),
                    render(renderer, case, wide, Size(306, 156)))
            }
        }
    }
}
