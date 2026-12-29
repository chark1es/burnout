package dev.spwnd.burnout.plugin

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.Bundle
import android.view.View
import android.widget.RemoteViews
import java.time.LocalDate
import java.time.ZoneId
import org.json.JSONObject

open class StreakWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) =
        receiveOnIO { Widgets.refresh(context) }
    override fun onDisabled(context: Context) = receiveOnIO { Widgets.refresh(context) }
    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) =
        receiveOnIO { Widgets.refresh(context) }
}

class HistoryWidget : StreakWidget()

class DayChanged : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = receiveOnIO { Widgets.refresh(context) }
}

internal object Widgets {
    private fun store(context: Context) = context.getSharedPreferences("burnout_widget", 0)

    @Synchronized
    fun clear(context: Context) {
        check(store(context).edit().clear().commit())
        refresh(context)
    }

    @Synchronized
    fun save(context: Context, snapshot: String) {
        if (store(context).getString("snapshot", null) == snapshot) return
        require(JSONObject(snapshot).getInt("v") == 1)
        check(store(context).edit().putString("snapshot", snapshot).commit())
        refresh(context)
    }

    @Synchronized
    fun refresh(context: Context) {
        val manager = AppWidgetManager.getInstance(context)
        val today = LocalDate.now()
        val renderer = Renderer(context, today)
        var installed = false
        for (provider in listOf(StreakWidget::class.java, HistoryWidget::class.java)) {
            for (id in manager.getAppWidgetIds(ComponentName(context, provider))) {
                installed = true
                manager.updateAppWidget(id, renderer.views(provider, manager.getAppWidgetOptions(id)))
            }
        }
        val alarm = context.getSystemService(AlarmManager::class.java)!!
        val change = PendingIntent.getBroadcast(context, 0, Intent(context, DayChanged::class.java), PendingIntent.FLAG_IMMUTABLE)
        // One non-wakeup alarm for all instances. A sleeping phone can redraw when it wakes.
        if (installed) {
            val midnight = today.plusDays(1).atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli()
            alarm.set(AlarmManager.RTC, midnight, change)
        } else alarm.cancel(change)
    }

    // Read one consistent snapshot for every size and both providers.
    class Renderer(private val context: Context, private val today: LocalDate) {
        private val data = runCatching { JSONObject(store(context).getString("snapshot", null) ?: "{}") }.getOrNull()

        fun views(provider: Class<out StreakWidget>, options: Bundle): RemoteViews {
            val views = RemoteViews(context.packageName, R.layout.widget)
            views.setOnClickPendingIntent(R.id.widget, openBurnout(context))
            val days = data?.optJSONObject("days")
            val streak = data?.optJSONObject("streak_by_day")?.optJSONObject(today.toString())
            val count = streak?.optInt("n") ?: 0
            if (days == null || (count == 0 && days.length() == 0)) {
                // A host may reapply these actions to an already populated layout.
                views.setViewVisibility(R.id.empty, View.VISIBLE)
                views.setViewVisibility(R.id.content, View.GONE)
                views.setImageViewResource(R.id.content, 0)
                return views
            }
            val message = when {
                count <= 0 -> context.getString(R.string.widget_empty)
                streak?.optBoolean("done") == true -> "Done today"
                streak?.optBoolean("due", true) == false -> "Resting is fine"
                else -> "Log a set today"
            }
            val wide = provider == HistoryWidget::class.java
            val bitmap = draw(context, options, wide, count, message, today, days, data.optString("week_start") == "sunday")
            views.setViewVisibility(R.id.empty, View.GONE)
            views.setViewVisibility(R.id.content, View.VISIBLE)
            views.setImageViewBitmap(R.id.content, bitmap)
            views.setContentDescription(R.id.content, "$count day streak. $message.")
            return views
        }
    }

    private fun draw(context: Context, options: Bundle, wide: Boolean, count: Int, message: String,
                     today: LocalDate, days: JSONObject, sunday: Boolean): Bitmap {
        // Transparent white cells composite over the panel, including its glow.
        val levels = intArrayOf(38, 92, 148, 204, 255) // 15%, 36%, 58%, 80%, 100%
        val landscape = context.resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
        val w = if (landscape) AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH else AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH
        val h = if (landscape) AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT else AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT
        val width = (options.getInt(w, if (wide) 250 else 110) - 20).coerceIn(60, 480).toFloat()
        val height = (options.getInt(h, 80) - 20).coerceIn(44, 185).toFloat()
        // Cap pixel count even on high-density screens to stay within RemoteViews limits.
        val scale = context.resources.displayMetrics.density.coerceAtMost(2.0f)
        val bitmap = Bitmap.createBitmap((width * scale).toInt(), (height * scale).toInt(), Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap).apply { scale(scale, scale) }
        val textWidth = if (wide) minOf(116f, width * .38f) else width
        // Static subsets of the UI fonts. Only the bitmap crosses into the launcher,
        // so RemoteViews never needs to load a custom font from another package.
        fun textPaint(font: Int, text: String, maxSize: Float, tracking: Float = 0f) =
            Paint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG).apply {
                color = Color.WHITE
                letterSpacing = tracking
                typeface = context.resources.getFont(font)
                textSize = maxSize
                textSize *= minOf(1f, (textWidth - 2f) / measureText(text))
            }
        val label = "Day streak"
        val caption = textPaint(R.font.host_semibold, label, minOf(17f, height * .23f))
        val detail = textPaint(R.font.host_text, message, minOf(13f, height * .22f)).apply { alpha = 230 }
        val gap = minOf(8f, height * .07f)
        val lines = gap + caption.textSize * 1.1f + gap / 2 + detail.textSize
        val numeral = count.toString()
        val digits = textPaint(R.font.host_semibold, numeral, minOf(76f, (height - lines) / .72f), -.05f)
        // Centre the visible stack using Host Grotesk's 0.7 em cap height.
        val top = (height - lines - digits.textSize * .72f) / 2
        canvas.drawText(numeral, 0f, top + digits.textSize * .70f, digits)
        val labelTop = top + digits.textSize * .72f + gap
        canvas.drawText(label, 0f, labelTop + caption.textSize * .80f, caption)
        val statusTop = labelTop + caption.textSize * 1.1f + gap / 2
        canvas.drawText(message, 0f, statusTop + detail.textSize * .75f, detail)
        if (wide) {
            val ink = Paint(Paint.ANTI_ALIAS_FLAG)
            val space = width - textWidth - 8f
            val pitch = minOf(height / 7f, space / 8f).coerceAtLeast(3f)
            val weeks = (space / pitch).toInt().coerceIn(1, 26)
            val side = pitch * .82f
            val radius = minOf(5f, side * .22f)
            val inset = (pitch - side) / 2
            val outline = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                color = Color.WHITE
                style = Paint.Style.STROKE
                strokeWidth = minOf(2f, pitch * .16f)
            }
            val first = today.minusDays(((today.dayOfWeek.value - if (sunday) 0 else 1) % 7).toLong())
                .minusWeeks(weeks.toLong() - 1)
            for (col in 0 until weeks) for (row in 0..6) {
                val date = first.plusDays(col * 7L + row)
                if (date > today) continue
                val x = width - (weeks - col) * pitch + inset
                val y = (height - pitch * 7) / 2 + row * pitch + inset
                ink.color = Color.argb(levels[days.optInt(date.toString()).coerceIn(0, 4)], 255, 255, 255)
                canvas.drawRoundRect(x, y, x + side, y + side, radius, radius, ink)
                if (date == today) {
                    canvas.drawRoundRect(x, y, x + side, y + side, radius, radius, outline)
                }
            }
        }
        return bitmap
    }
}
