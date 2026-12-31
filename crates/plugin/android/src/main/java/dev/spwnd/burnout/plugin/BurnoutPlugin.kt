package dev.spwnd.burnout.plugin

import android.Manifest
import android.app.Activity
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Environment
import android.view.HapticFeedbackConstants
import androidx.activity.result.ActivityResult
import androidx.core.content.FileProvider
import app.tauri.annotation.*
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.*

private const val fileLimit = 20 * 1024 * 1024

@TauriPlugin(permissions = [
    Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "notifications"),
    Permission(strings = [Manifest.permission.ACCESS_COARSE_LOCATION], alias = "location"),
])
class BurnoutPlugin(private val host: Activity) : Plugin(host) {
    private val context = host.applicationContext
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    // Keep timer revisions, permission replies and cancellation in order off the UI thread.
    private val timers = Dispatchers.IO.limitedParallelism(1)
    private var generation = 0
    private var requesting: Int? = null

    private fun pictures() = context.getExternalFilesDir(Environment.DIRECTORY_PICTURES)

    init {
        val started = System.currentTimeMillis()
        scope.launch(Dispatchers.IO) {
            runCatching { Captures.sweep(pictures(), started) }
        }
    }

    @Command
    fun photoRead(invoke: Invoke) {
        scope.launch(Dispatchers.IO) {
            try {
                Captures.remove(pictures(), invoke.getArgs().getString("name"))
                invoke.resolve()
            } catch (_: Exception) { invoke.reject("Could not remove the photo.") }
        }
    }

    @Command
    fun locationRead(invoke: Invoke) {
        scope.launch {
            // Only the switch in the app may bring up the system prompt.
            val ask = invoke.getArgs().optBoolean("ask", false)
            if (ask && !Place.permitted(context)) {
                requestPermissionForAlias("location", invoke, "afterLocation")
            } else invoke.resolve(Place.read(context, ask))
        }
    }

    @PermissionCallback
    fun afterLocation(invoke: Invoke) {
        scope.launch { invoke.resolve(Place.read(context, true)) }
    }

    // Host-only commands. No corresponding WebView permissions are declared.
    @Command
    fun readToken(invoke: Invoke) {
        scope.launch(Dispatchers.IO) {
            try {
                val result = JSObject()
                Session.read(context)?.let { result.put("token", it) }
                invoke.resolve(result)
            } catch (_: Exception) { invoke.reject("Could not read the session.") }
        }
    }

    @Command
    fun storeToken(invoke: Invoke) {
        scope.launch(Dispatchers.IO) {
            try {
                val args = invoke.getArgs()
                Session.write(context, if (args.isNull("token")) null else args.getString("token"))
                invoke.resolve()
            } catch (_: Exception) { invoke.reject("Could not save the session.") }
        }
    }

    @Command
    fun clearDeviceData(invoke: Invoke) {
        scope.launch(timers) {
            generation++
            try {
                RestReceiver.cancel(context)
                withContext(Dispatchers.IO) {
                    Widgets.clear(context)
                    check(File(context.cacheDir, "exports").deleteRecursively())
                    Captures.sweep(pictures())
                }
                invoke.resolve()
            } catch (_: Exception) { invoke.reject("Could not clear device data.") }
        }
    }

    @Command
    fun healthStatus(invoke: Invoke) {
        scope.launch(Dispatchers.IO) { invoke.resolve(JSObject().put("status", Health.status(context))) }
    }

    @Command
    fun healthRequest(invoke: Invoke) {
        scope.launch(Dispatchers.IO) {
            val status = Health.status(context)
            if (status in setOf("unavailable", "needs_install", "granted")) {
                invoke.resolve(JSObject().put("status", status))
            } else {
                try {
                    val request = Health.request(context)
                    withContext(Dispatchers.Main.immediate) {
                        startActivityForResult(invoke, request, "afterHealth")
                    }
                }
                catch (_: Exception) { invoke.resolve(JSObject().put("status", "unavailable")) }
            }
        }
    }

    @ActivityCallback
    fun afterHealth(invoke: Invoke, @Suppress("UNUSED_PARAMETER") result: ActivityResult) = healthStatus(invoke)

    @Command
    fun healthRead(invoke: Invoke) {
        scope.launch(Dispatchers.IO) {
            val args = invoke.getArgs()
            invoke.resolve(Health.read(context, args.optLong("startMs", -1), args.optLong("endMs", -1)))
        }
    }

    @Command
    fun healthOpenSettings(invoke: Invoke) {
        scope.launch {
            try {
                val intent = withContext(Dispatchers.IO) { Health.settings(context) }
                host.startActivity(intent)
                invoke.resolve()
            } catch (_: Exception) { invoke.reject("Health Connect settings are unavailable.") }
        }
    }

    @Command
    fun widgetUpdate(invoke: Invoke) {
        scope.launch(Dispatchers.IO) {
            try {
                Widgets.save(context, invoke.getArgs().getString("snapshot"))
                invoke.resolve()
            } catch (_: Exception) { invoke.reject("Could not refresh widgets.") }
        }
    }

    private fun permitted() = Build.VERSION.SDK_INT < 33 ||
        context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    @Command
    fun timerSchedule(invoke: Invoke) {
        scope.launch(timers) {
            generation++
            RestReceiver.cancel(context)
            val prefs = context.getSharedPreferences("burnout_permissions", Context.MODE_PRIVATE)
            if (!permitted() && !prefs.getBoolean("notificationsAsked", false)) {
                prefs.edit().putBoolean("notificationsAsked", true).apply()
                requesting = generation
                withContext(Dispatchers.Main.immediate) {
                    requestPermissionForAlias("notifications", invoke, "afterPermission")
                }
            } else schedule(invoke, permitted())
        }
    }

    @PermissionCallback
    fun afterPermission(invoke: Invoke) {
        scope.launch(timers) {
            schedule(invoke, requesting == generation && permitted())
            requesting = null
        }
    }

    private fun schedule(invoke: Invoke, enabled: Boolean) {
        val args = invoke.getArgs()
        val scheduled = enabled && runCatching {
            RestReceiver.schedule(context, args.getLong("atMs"), args.getString("title"),
                args.getString("body"), args.optBoolean("sound", true))
        }.getOrDefault(false)
        invoke.resolve(JSObject().put("scheduled", scheduled))
    }

    @Command
    fun timerCancel(invoke: Invoke) {
        scope.launch(timers) {
            generation++
            RestReceiver.cancel(context)
            invoke.resolve()
        }
    }

    @Command
    fun shareFile(invoke: Invoke) {
        scope.launch {
            try {
                val uri = withContext(Dispatchers.IO) {
                    val args = invoke.getArgs()
                    val filename = args.getString("filename")
                    require(filename.matches(Regex("[A-Za-z0-9_.-]{1,120}\\.json")))
                    val data = args.getString("contents").toByteArray()
                    require(data.size <= fileLimit)
                    val folder = File(context.cacheDir, "exports").apply { mkdirs() }
                    folder.listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - 86400000 }?.forEach { it.delete() }
                    val file = File(folder, filename).apply { writeBytes(data) }
                    FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
                }
                val send = Intent(Intent.ACTION_SEND).apply {
                    type = "application/json"
                    putExtra(Intent.EXTRA_STREAM, uri)
                    clipData = ClipData.newRawUri("Burnout export", uri)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                host.startActivity(Intent.createChooser(send, "Save or share your workouts"))
                invoke.resolve(JSObject().put("shared", true))
            } catch (_: Exception) { invoke.resolve(JSObject().put("shared", false)) }
        }
    }

    @Command
    fun pickFile(invoke: Invoke) {
        scope.launch {
            val open = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = "*/*"
                putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("application/json", "text/plain", "application/octet-stream"))
            }
            try { startActivityForResult(invoke, open, "afterPick") }
            catch (_: Exception) { invoke.reject("Could not open the file picker.") }
        }
    }

    @ActivityCallback
    fun afterPick(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) return invoke.resolve(JSObject())
        if (uri.scheme != "content") return invoke.reject("Choose a document.")
        scope.launch(Dispatchers.IO) {
            try {
                val bytes = ByteArrayOutputStream()
                requireNotNull(context.contentResolver.openInputStream(uri)).use { input ->
                    val chunk = ByteArray(8192)
                    while (true) {
                        val n = input.read(chunk)
                        if (n < 0) break
                        require(bytes.size() + n <= fileLimit)
                        bytes.write(chunk, 0, n)
                    }
                }
                invoke.resolve(JSObject().put("contents", bytes.toByteArray().decodeToString(throwOnInvalidSequence = true)))
            } catch (_: Exception) { invoke.reject("Choose a readable JSON file up to 20 MB.") }
        }
    }

    @Command
    fun haptic(invoke: Invoke) {
        scope.launch {
            val kind = when (invoke.getArgs().getString("kind")) {
                "success" -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.LONG_PRESS
                "warning" -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.LONG_PRESS
                else -> HapticFeedbackConstants.KEYBOARD_TAP
            }
            host.window.decorView.performHapticFeedback(kind)
            invoke.resolve()
        }
    }
}
