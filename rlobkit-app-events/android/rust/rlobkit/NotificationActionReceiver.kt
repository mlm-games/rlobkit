package rust.rlobkit

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Delivers notification action-button and dismiss events to the native side. */
class NotificationActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        RlobKitMainActivity.ensureNativeLibrary(context)
        val roomId = intent.getStringExtra(EXTRA_ROOM_ID) ?: return
        val action = intent.action ?: return
        try {
            NotificationActionBridge.nativeNotificationAction(roomId, action)
        } catch (_: Throwable) {
        }
    }

    companion object {
        const val EXTRA_ROOM_ID = "room_id"
        const val ACTION_MARK_READ = "org.mlm.rlobkit.MARK_READ"
        const val ACTION_DISMISS = "org.mlm.rlobkit.DISMISS"
        const val ACTION_DECLINE_CALL = "org.mlm.rlobkit.DECLINE_CALL"
    }
}

/** Holds the JNI entry point for [NotificationActionReceiver]. */
object NotificationActionBridge {
    external fun nativeNotificationAction(roomId: String, action: String)
}
