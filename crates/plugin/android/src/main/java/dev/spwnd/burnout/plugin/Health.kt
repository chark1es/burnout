package dev.spwnd.burnout.plugin

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.health.connect.client.HealthConnectClient
import androidx.health.connect.client.PermissionController
import androidx.health.connect.client.aggregate.AggregateMetric
import androidx.health.connect.client.permission.HealthPermission
import androidx.health.connect.client.records.ActiveCaloriesBurnedRecord
import androidx.health.connect.client.records.ExerciseSessionRecord
import androidx.health.connect.client.records.HeartRateRecord
import androidx.health.connect.client.records.RestingHeartRateRecord
import androidx.health.connect.client.records.StepsRecord
import androidx.health.connect.client.request.AggregateGroupByDurationRequest
import androidx.health.connect.client.request.AggregateRequest
import androidx.health.connect.client.time.TimeRangeFilter
import app.tauri.plugin.JSObject
import java.time.Duration
import java.time.Instant
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray

class HealthRationale : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val gap = (24 * resources.displayMetrics.density).toInt()
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(gap, gap * 2, gap, gap * 2)
            setBackgroundColor(context.getColor(R.color.page_ground))
        }
        fun paragraph(content: String, size: Float) {
            column.addView(TextView(this).apply {
                text = content
                textSize = size
                setTextColor(context.getColor(R.color.page_ink))
                setPadding(0, 0, 0, gap)
            })
        }
        paragraph("Burnout and Health Connect", 26f)
        paragraph("Burnout can show your heart rate, active calories and exercise time next to a workout, and your steps, active calories and resting heart rate under Activity.", 18f)
        paragraph("You choose which readings to allow. Burnout never writes to Health Connect or saves, shares or exports your readings. You can change access in Health Connect at any time. Logging works without it.", 18f)
        column.addView(Button(this).apply {
            text = "Done"
            setOnClickListener { finish() }
        })
        setContentView(ScrollView(this).apply { addView(column) })
    }
}

internal object Health {
    private const val provider = "com.google.android.apps.healthdata"
    private val heart = HealthPermission.getReadPermission(HeartRateRecord::class)
    private val energy = HealthPermission.getReadPermission(ActiveCaloriesBurnedRecord::class)
    private val exercise = HealthPermission.getReadPermission(ExerciseSessionRecord::class)
    private val resting = HealthPermission.getReadPermission(RestingHeartRateRecord::class)
    private val steps = HealthPermission.getReadPermission(StepsRecord::class)
    private val reads = setOf(heart, energy, exercise, resting, steps)

    private fun availability(context: Context): String? {
        if (Build.VERSION.SDK_INT < 28) return "unavailable"
        return when (HealthConnectClient.getSdkStatus(context)) {
            HealthConnectClient.SDK_AVAILABLE -> null
            HealthConnectClient.SDK_UNAVAILABLE_PROVIDER_UPDATE_REQUIRED -> "needs_install"
            else -> "unavailable"
        }
    }

    private fun preferences(context: Context) = context.getSharedPreferences("burnout_permissions", 0)

    suspend fun status(context: Context): String = try {
        availability(context) ?: withTimeoutOrNull(4000) {
            val granted = HealthConnectClient.getOrCreate(context).permissionController.getGrantedPermissions()
            when {
                granted.containsAll(reads) -> "granted"
                granted.any { it in reads } -> "partial"
                preferences(context).getBoolean("healthAsked", false) -> "denied"
                else -> "not_asked"
            }
        } ?: "unavailable"
    } catch (_: Exception) { "unavailable" }

    fun request(context: Context): Intent {
        val intent = PermissionController.createRequestPermissionResultContract().createIntent(context, reads)
        preferences(context).edit().putBoolean("healthAsked", true).apply()
        return intent
    }

    fun settings(context: Context): Intent = when (availability(context)) {
        "needs_install" -> Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=$provider"))
        "unavailable" -> Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
        else -> Intent(HealthConnectClient.ACTION_HEALTH_CONNECT_SETTINGS)
    }

    suspend fun read(context: Context, start: Long, end: Long): JSObject {
        val samples = JSONArray()
        val result = JSObject().put("samples", samples)
        if (start < 0 || end <= start || end - start > 7 * 86_400_000L) return result
        try {
            withTimeoutOrNull(8000) {
                if (availability(context) != null) return@withTimeoutOrNull
                val client = HealthConnectClient.getOrCreate(context)
                val granted = client.permissionController.getGrantedPermissions()
                val range = TimeRangeFilter.between(Instant.ofEpochMilli(start), Instant.ofEpochMilli(end))
                val metrics = mutableSetOf<AggregateMetric<*>>()
                if (heart in granted) metrics.addAll(listOf(HeartRateRecord.BPM_AVG, HeartRateRecord.BPM_MIN, HeartRateRecord.BPM_MAX))
                if (resting in granted) metrics.add(RestingHeartRateRecord.BPM_AVG)
                if (energy in granted) metrics.add(ActiveCaloriesBurnedRecord.ACTIVE_CALORIES_TOTAL)
                if (exercise in granted) metrics.add(ExerciseSessionRecord.EXERCISE_DURATION_TOTAL)
                if (steps in granted) metrics.add(StepsRecord.COUNT_TOTAL)
                if (metrics.isEmpty()) return@withTimeoutOrNull
                val totals = client.aggregate(AggregateRequest(metrics, range))
                totals[HeartRateRecord.BPM_AVG]?.let { result.put("avgHeartRate", it) }
                totals[HeartRateRecord.BPM_MIN]?.let { result.put("minHeartRate", it) }
                totals[HeartRateRecord.BPM_MAX]?.let { result.put("maxHeartRate", it) }
                totals[RestingHeartRateRecord.BPM_AVG]?.let { result.put("restingHeartRate", it) }
                totals[ActiveCaloriesBurnedRecord.ACTIVE_CALORIES_TOTAL]?.let { result.put("activeCalories", it.inKilocalories) }
                totals[ExerciseSessionRecord.EXERCISE_DURATION_TOTAL]?.let { result.put("workoutMinutes", it.toMillis() / 60000.0) }
                totals[StepsRecord.COUNT_TOTAL]?.let { result.put("steps", it) }
                if (heart in granted) {
                    val width = Duration.ofMillis(maxOf(1000L, (end - start + 119) / 120))
                    val request = AggregateGroupByDurationRequest(setOf(HeartRateRecord.BPM_AVG), range, width)
                    for (bucket in client.aggregateGroupByDuration(request).take(120)) {
                        bucket.result[HeartRateRecord.BPM_AVG]?.let { bpm ->
                            samples.put(JSObject().put("t", bucket.startTime.toEpochMilli()).put("bpm", bpm))
                        }
                    }
                }
            }
        } catch (_: Exception) {
            // Store locked, permission revoked, or buckets unsupported. Keep any totals already read.
        }
        return result
    }
}
