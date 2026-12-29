package dev.spwnd.burnout.plugin

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// A broadcast can arrive before SharedPreferences has finished loading from disk.
internal fun BroadcastReceiver.receiveOnIO(work: () -> Unit) {
    val pending = goAsync()
    CoroutineScope(Dispatchers.IO).launch {
        try { work() } finally { pending.finish() }
    }
}

internal fun openBurnout(context: Context): PendingIntent = PendingIntent.getActivity(
    context, 0, context.packageManager.getLaunchIntentForPackage(context.packageName),
    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
)

class RestReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        receiveOnIO { deliver(context, intent) }
    }

    companion object {
        // Keep the existing audible channel and its user choices. Channel sound
        // is immutable after creation, so quiet reminders need a separate ID.
        private fun channel(sound: Boolean) = if (sound) "rest" else "rest_silent"
        internal fun reminderChannel(sound: Boolean): NotificationChannel {
            val label = if (sound) "Rest timer" else "Rest timer (silent)"
            val reminder = NotificationChannel(channel(sound), label, NotificationManager.IMPORTANCE_HIGH)
            if (!sound) reminder.setSound(null, null)
            return reminder
        }
        private const val id = 11
        private var delivery: Job? = null
        private fun prefs(context: Context) = context.getSharedPreferences("burnout_rest", 0)
        private fun alarms(context: Context) = context.getSystemService(AlarmManager::class.java)!!
        private fun notices(context: Context) = context.getSystemService(NotificationManager::class.java)!!

        private fun clear(context: Context) {
            delivery?.cancel()
            delivery = null
            val old = PendingIntent.getBroadcast(context, id, Intent(context, RestReceiver::class.java),
                PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE)
            if (old != null) {
                alarms(context).cancel(old)
                old.cancel()
            }
            prefs(context).edit().remove("token").apply()
        }

        @Synchronized
        fun cancel(context: Context) {
            clear(context)
            notices(context).cancel(id)
        }

        @Synchronized
        fun schedule(context: Context, at: Long, title: String, body: String, sound: Boolean): Boolean {
            cancel(context)
            val delayMs = at - System.currentTimeMillis()
            if (delayMs !in 1L..3_600_000L) return false
            val reminder = reminderChannel(sound)
            notices(context).createNotificationChannel(reminder)
            if (!notices(context).areNotificationsEnabled() ||
                notices(context).getNotificationChannel(reminder.id)?.importance == NotificationManager.IMPORTANCE_NONE) return false
            val token = UUID.randomUUID().toString()
            val intent = Intent(context, RestReceiver::class.java)
                .putExtra("token", token).putExtra("at", at).putExtra("sound", sound)
                .putExtra("title", title.take(100)).putExtra("body", body.take(240))
            val pending = PendingIntent.getBroadcast(context, id, intent, PendingIntent.FLAG_IMMUTABLE)
            prefs(context).edit().putString("token", token).apply()
            // Android may batch idle alarms. The coroutine covers the awake process
            // without holding a wake lock or requesting exact alarm access.
            alarms(context).setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pending)
            delivery = CoroutineScope(Dispatchers.IO).launch {
                delay(delayMs)
                deliver(context, intent)
            }
            return true
        }

        @Synchronized
        private fun deliver(context: Context, intent: Intent) {
            val token = intent.getStringExtra("token") ?: return
            if (prefs(context).getString("token", null) != token) return
            clear(context)
            if (System.currentTimeMillis() - intent.getLongExtra("at", 0) > 300_000) return
            val notification = Notification.Builder(context, channel(intent.getBooleanExtra("sound", true)))
                .setSmallIcon(R.drawable.rest_icon)
                .setContentTitle(intent.getStringExtra("title"))
                .setContentText(intent.getStringExtra("body"))
                .setCategory(Notification.CATEGORY_REMINDER)
                .setContentIntent(openBurnout(context))
                .setAutoCancel(true)
                .build()
            try { notices(context).notify(id, notification) }
            catch (_: SecurityException) { /* Permission was revoked after scheduling. */ }
        }
    }
}
