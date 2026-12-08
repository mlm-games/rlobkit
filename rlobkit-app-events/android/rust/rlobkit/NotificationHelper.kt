package rust.rlobkit

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build

object NotificationHelper {
    private const val CHANNEL_ID = "messages"
    private const val CHANNEL_NAME = "Messages"
    private const val NOTIFICATION_ID = 1

    @JvmStatic
    fun post(
        ctx: Context,
        tag: String,
        title: String,
        body: String,
        deepLink: String,
        vibrate: Boolean,
        number: Int,
    ): Boolean {
        return try {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
            val mgr = ctx.getSystemService(NotificationManager::class.java) ?: return false
            if (mgr.getNotificationChannel(CHANNEL_ID) == null) {
                mgr.createNotificationChannel(
                    NotificationChannel(CHANNEL_ID, CHANNEL_NAME, NotificationManager.IMPORTANCE_HIGH)
                )
            }
            val builder = Notification.Builder(ctx, CHANNEL_ID)
                .setSmallIcon(smallIcon(ctx))
                .setContentTitle(title)
                .setContentText(body)
                .setAutoCancel(true)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                builder.setStyle(Notification.BigTextStyle().bigText(body))
            }
            if (number > 0) builder.setNumber(number)
            if (vibrate) builder.setVibrate(longArrayOf(0, 250, 250, 250))
            if (deepLink.isNotEmpty()) {
                val intent = Intent(Intent.ACTION_VIEW, Uri.parse(deepLink)).apply {
                    flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                builder.setContentIntent(
                    PendingIntent.getActivity(ctx, tag.hashCode(), intent, flags)
                )
            }
            mgr.notify(tag, NOTIFICATION_ID, builder.build())
            true
        } catch (t: Throwable) {
            false
        }
    }

    @JvmStatic
    fun cancel(ctx: Context, tag: String) {
        try {
            ctx.getSystemService(NotificationManager::class.java)?.cancel(tag, NOTIFICATION_ID)
        } catch (t: Throwable) {
            // Nothing to clean up when the manager is unavailable.
        }
    }

    private fun smallIcon(ctx: Context): Int {
        val icon = try {
            ctx.applicationInfo.icon
        } catch (t: Throwable) {
            0
        }
        return if (icon != 0) icon else android.R.drawable.sym_def_app_icon
    }
}
