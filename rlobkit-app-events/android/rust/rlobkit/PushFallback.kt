package rust.rlobkit

import android.content.Context
import android.util.Log
import org.json.JSONObject

/**
 * Notification for a push that arrived while the app was not running: with no
 * Rust callback registered there is nobody else to surface the wake-up, so the
 * receiver posts a summary from the payload itself.
 */
object PushFallback {
    private const val TAG = "rlobkit-push"

    fun post(ctx: Context, raw: ByteArray) {
        try {
            val root = JSONObject(String(raw, Charsets.UTF_8))
            val notification = root.optJSONObject("notification") ?: root
            val roomId = notification.optString("room_id").ifEmpty { root.optString("room_id") }
            if (roomId.isEmpty()) return
            val roomName = notification.optString("room_name")
                .ifEmpty { root.optString("room_name") }
            val sender = notification.optString("sender_display_name")
                .ifEmpty { notification.optString("sender") }
                .ifEmpty { root.optString("sender_display_name") }
                .ifEmpty { root.optString("sender") }
            val content = notification.optJSONObject("content") ?: root.optJSONObject("content")
            val body = content?.optString("body").orEmpty()
            val appName = ctx.applicationInfo.loadLabel(ctx.packageManager).toString()
            val title = roomName.ifEmpty { sender }.ifEmpty { appName }
            NotificationHelper.postConversation(
                ctx,
                roomId,
                title,
                sender.ifEmpty { title },
                body.ifEmpty { "New message" },
                "https://matrix.to/#/$roomId",
                "",
                false,
                0,
            )
        } catch (t: Throwable) {
            Log.w(TAG, "push fallback failed", t)
        }
    }
}
