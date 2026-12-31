package dev.spwnd.burnout.plugin

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationManager
import android.os.Build
import android.os.CancellationSignal
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import app.tauri.plugin.JSObject
import kotlin.coroutines.resume
import kotlin.math.roundToInt
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull

/** One rough position for a meal estimate. Nothing is stored and nothing runs in the background. */
internal object Place {
    private const val recent = 15 * 60_000L

    fun permitted(context: Context) =
        context.checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

    suspend fun read(context: Context, ask: Boolean): JSObject {
        if (!permitted(context)) return JSObject().put("status", "denied")
        val location = try { find(context, if (ask) 15_000 else 4000) } catch (_: Exception) { null }
            ?: return JSObject().put("status", "unavailable")
        // Hundredths of a degree, about a kilometre. The exact position stays here.
        return JSObject().put("status", "ok")
            .put("lat", (location.latitude * 100).roundToInt())
            .put("lon", (location.longitude * 100).roundToInt())
    }

    @SuppressLint("MissingPermission")
    private suspend fun find(context: Context, limit: Long): Location? {
        val manager = context.getSystemService(LocationManager::class.java) ?: return null
        val providers = buildList {
            if (Build.VERSION.SDK_INT >= 31) add(LocationManager.FUSED_PROVIDER)
            add(LocationManager.NETWORK_PROVIDER)
        }.filter { manager.allProviders.contains(it) && manager.isProviderEnabled(it) }
        val now = System.currentTimeMillis()
        providers.mapNotNull { manager.getLastKnownLocation(it) }
            .filter { now - it.time in 0..recent }
            .maxByOrNull { it.time }?.let { return it }
        val provider = providers.firstOrNull() ?: return null
        // A meal waits only briefly. An estimate without a place beats a slow one.
        return withTimeoutOrNull(limit) {
            suspendCancellableCoroutine { waiting ->
                val signal = CancellationSignal()
                waiting.invokeOnCancellation { signal.cancel() }
                LocationManagerCompat.getCurrentLocation(manager, provider, signal, ContextCompat.getMainExecutor(context)) {
                    if (waiting.isActive) waiting.resume(it)
                }
            }
        }
    }
}
