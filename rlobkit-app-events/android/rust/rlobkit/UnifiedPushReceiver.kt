package rust.rlobkit

import android.util.Log
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

class UnifiedPushReceiver : PushService() {
    override fun onMessage(message: PushMessage, instance: String) {
        Log.i(TAG, "onMessage instance=$instance bytes=${message.content.size}")
        RlobKitMainActivity.ensureNativeLibrary(applicationContext)
        val handled = try {
            nativeOnMessage(message.content)
        } catch (t: Throwable) {
            Log.w(TAG, "onMessage callback failed", t)
            false
        }
        if (!handled) {
            PushFallback.post(applicationContext, message.content)
        }
    }

    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        Log.i(TAG, "onNewEndpoint instance=$instance host=${try { android.net.Uri.parse(endpoint.url).host } catch (t: Throwable) { null }}")
        RlobKitMainActivity.ensureNativeLibrary(applicationContext)
        try {
            UnifiedPushBridge.saveEndpoint(applicationContext, endpoint.url)
        } catch (t: Throwable) {
            Log.w(TAG, "saving endpoint failed", t)
        }
        try {
            nativeOnEndpoint(endpoint.url)
        } catch (t: Throwable) {
            Log.w(TAG, "onNewEndpoint callback failed", t)
        }
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        Log.w(TAG, "registration failed for $instance: $reason")
    }

    override fun onUnregistered(instance: String) {
        Log.i(TAG, "unregistered for $instance")
    }

    private external fun nativeOnMessage(message: ByteArray): Boolean

    private external fun nativeOnEndpoint(endpoint: String)

    companion object {
        private const val TAG = "rlobkit-push"
    }
}
