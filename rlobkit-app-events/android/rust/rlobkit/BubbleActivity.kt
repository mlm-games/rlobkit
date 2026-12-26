package rust.rlobkit

import android.app.Activity
import android.os.Bundle
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView

/**
 * Thin native surface host for a conversation bubble. The Rust process that
 * already owns the main winit event loop renders this SurfaceView's ANativeWindow
 * through a second WGPU surface, so no second native event loop is needed.
 */
class BubbleActivity : Activity(), SurfaceHolder.Callback {
    private lateinit var surface: SurfaceView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        surface = SurfaceView(this)
        surface.holder.addCallback(this)
        setContentView(surface)
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        runCatching { nativeBubbleSurfaceCreated(holder.surface, intent?.dataString) }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        runCatching { nativeBubbleSurfaceChanged(width, height) }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        runCatching { nativeBubbleSurfaceDestroyed() }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        runCatching { nativeBubbleTouch(event.actionMasked, event.x, event.y) }
        return true
    }

    private external fun nativeBubbleSurfaceCreated(
        surface: android.view.Surface,
        intentData: String?,
    ): Boolean
    private external fun nativeBubbleSurfaceChanged(width: Int, height: Int)
    private external fun nativeBubbleSurfaceDestroyed()
    private external fun nativeBubbleTouch(action: Int, x: Float, y: Float)

    companion object {
        const val EXTRA_BUBBLE = "rust.rlobkit.BUBBLE"
    }
}
