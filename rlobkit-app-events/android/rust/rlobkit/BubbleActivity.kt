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

    override fun surfaceCreated(holder: SurfaceHolder) {
        val created = runCatching { nativeBubbleSurfaceCreated(holder.surface, intent?.dataString) }
            .onFailure { Log.e(TAG, "Could not attach bubble", it) }.getOrDefault(false)
        if (created) {
            active = WeakReference(this)
            applyScreenSecurity()
        } else {
            startActivity(Intent(this, RlobKitMainActivity::class.java).apply {
                action = Intent.ACTION_VIEW
                data = this@BubbleActivity.intent.data
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            })
            finish()
        }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (active?.get() === this) nativeBubbleSurfaceChanged(width, height)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (active?.get() !== this) return
        active = null
        nativeBubbleSurfaceDestroyed()
    }

    private fun applyScreenSecurity() {
        val flag = WindowManager.LayoutParams.FLAG_SECURE
        window.setFlags(if (RlobKitMainActivity.screenIsSecure) flag else 0, flag)
    }

    private external fun nativeBubbleSurfaceCreated(
        surface: android.view.Surface,
        intentData: String?,
    ): Boolean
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
