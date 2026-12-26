package rust.rlobkit

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.app.RemoteInput

/** Delivers notification action-button and dismiss events to the native side. */
class NotificationActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        RlobKitMainActivity.ensureNativeLibrary(context)
        val roomId = intent.getStringExtra(EXTRA_ROOM_ID) ?: return
        val action = intent.action ?: return
        try {
            if (action == ACTION_REPLY) {
                val text = RemoteInput.getResultsFromIntent(intent)
                    ?.getCharSequence(KEY_TEXT_REPLY)
                    ?.toString()
                    ?.trim()
                    .orEmpty()
                if (text.isNotEmpty()) {
                    NotificationActionBridge.nativeNotificationReply(roomId, text)
                }
            } else {
                NotificationActionBridge.nativeNotificationAction(roomId, action)
            }
        } catch (_: Throwable) {
        }
    }

    companion object {
        const val EXTRA_ROOM_ID = "room_id"
        const val ACTION_MARK_READ = "org.mlm.rlobkit.MARK_READ"
        const val ACTION_DISMISS = "org.mlm.rlobkit.DISMISS"
        const val ACTION_DECLINE_CALL = "org.mlm.rlobkit.DECLINE_CALL"
        const val ACTION_REPLY = "org.mlm.rlobkit.REPLY"
        const val KEY_TEXT_REPLY = "key_text_reply"
    }
}

/** Holds the JNI entry point for [NotificationActionReceiver]. */
object NotificationActionBridge {
    external fun nativeNotificationAction(roomId: String, action: String)
    external fun nativeNotificationReply(roomId: String, text: String)
}
