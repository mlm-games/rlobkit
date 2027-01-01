package rust.rlobkit

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowManager
import java.lang.ref.WeakReference

/**
 * Thin native surface host for a conversation bubble. The Rust process that
 * already owns the main winit event loop renders this SurfaceView's ANativeWindow
 * through a second WGPU surface, so no second native event loop is needed.
 */
class BubbleActivity : Activity(), SurfaceHolder.Callback {
    private lateinit var surface: SurfaceView
    private var resumed = false
    private var fallbackStarted = false
    private var attachedSurface: WeakReference<android.view.Surface>? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        RlobKitMainActivity.ensureNativeLibrary(this)
        applyScreenSecurity()
        surface = SurfaceView(this)
        surface.holder.addCallback(this)
        surface.setOnTouchListener { _, event ->
            if (active?.get() !== this) return@setOnTouchListener false
            fun send(index: Int, action: Int, history: Int = -1) {
                nativeBubbleTouch(
                    action,
                    event.getPointerId(index),
                    if (history < 0) event.getX(index) else event.getHistoricalX(index, history),
                    if (history < 0) event.getY(index) else event.getHistoricalY(index, history),
                    if (history < 0) event.eventTime else event.getHistoricalEventTime(history),
                )
            }
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN ->
                    send(event.actionIndex, MotionEvent.ACTION_DOWN)
                MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP ->
                    send(event.actionIndex, MotionEvent.ACTION_UP)
                MotionEvent.ACTION_MOVE -> {
                    for (h in 0 until event.historySize) {
                        for (i in 0 until event.pointerCount) send(i, MotionEvent.ACTION_MOVE, h)
                    }
                    for (i in 0 until event.pointerCount) send(i, MotionEvent.ACTION_MOVE)
                }
                MotionEvent.ACTION_CANCEL ->
                    for (i in 0 until event.pointerCount) send(i, MotionEvent.ACTION_CANCEL)
            }
            true
        }
        setContentView(surface)
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        attachCurrentSurface("resume")
        if (::surface.isInitialized) {
            surface.post {
                if (resumed) attachCurrentSurface("resume-post")
            }
        }
    }

    override fun onPause() {
        resumed = false
        super.onPause()
    }

    override fun onStop() {
        super.onStop()
    }

    override fun onDestroy() {
        detach("destroy")
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        nativeBubbleIntentChanged(intent.dataString.orEmpty())
        if (resumed) attachCurrentSurface("new-intent")
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        attachCurrentSurface("surface-created", holder)
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (active?.get() === this) {
            nativeBubbleSurfaceChanged(width, height)
        } else if (resumed) {
            attachCurrentSurface("surface-changed", holder)
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        detach("surface-destroyed")
    }

    private fun attachCurrentSurface(reason: String, holder: SurfaceHolder? = null) {
        if (fallbackStarted) return
        val targetHolder = holder ?: if (::surface.isInitialized) surface.holder else return
        val target = runCatching { targetHolder.surface }.getOrNull() ?: return
        if (!target.isValid) return
        if (active?.get() === this && attachedSurface?.get() === target) {
            notifyFrame(targetHolder)
            return
        }
        if (active?.get() === this) detach("surface-replaced")
        val data = intent?.dataString
        val created = runCatching { nativeBubbleSurfaceCreated(target, data) }
            .onFailure { Log.e(TAG, "Could not attach bubble ($reason)", it) }
            .getOrDefault(false)
        if (!created) {
            Log.w(TAG, "Native bubble surface unavailable ($reason); forwarding to main activity")
            fallbackToMain()
            return
        }
        attachedSurface = WeakReference(target)
        active = WeakReference(this)
        applyScreenSecurity()
        notifyFrame(targetHolder)
        Log.d(TAG, "Attached bubble surface ($reason) for ${data ?: "<no data>"}")
    }

    private fun notifyFrame(holder: SurfaceHolder) {
        val frame = runCatching { holder.surfaceFrame }.getOrNull()
        if (frame != null && frame.width() > 0 && frame.height() > 0) {
            nativeBubbleSurfaceChanged(frame.width(), frame.height())
        }
    }

    private fun detach(reason: String) {
        if (active?.get() !== this) return
        attachedSurface = null
        active = null
        runCatching { nativeBubbleSurfaceDestroyed() }
            .onFailure { Log.e(TAG, "Could not detach bubble ($reason)", it) }
        Log.d(TAG, "Detached bubble surface ($reason)")
    }

    private fun fallbackToMain() {
        if (fallbackStarted) return
        fallbackStarted = true
        runCatching {
            startActivity(Intent(this, RlobKitMainActivity::class.java).apply {
                action = intent?.action ?: Intent.ACTION_VIEW
                data = intent?.data
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            })
        }.onFailure { Log.e(TAG, "Could not forward bubble to main activity", it) }
        finish()
    }

    private fun applyScreenSecurity() {
        val flag = WindowManager.LayoutParams.FLAG_SECURE
        window.setFlags(if (RlobKitMainActivity.screenIsSecure) flag else 0, flag)
    }

    private external fun nativeBubbleSurfaceCreated(
        surface: android.view.Surface,
        intentData: String?,
    ): Boolean
    private external fun nativeBubbleIntentChanged(intentData: String)
    private external fun nativeBubbleSurfaceChanged(width: Int, height: Int)
    private external fun nativeBubbleSurfaceDestroyed()
    private external fun nativeBubbleTouch(action: Int, id: Int, x: Float, y: Float, timeMs: Long)

    companion object {
        private const val TAG = "rlobkit-bubble"
        private var active: WeakReference<BubbleActivity>? = null
        internal fun refreshScreenSecurity() = active?.get()?.applyScreenSecurity()
        const val EXTRA_BUBBLE = "rust.rlobkit.BUBBLE"
    }
}
