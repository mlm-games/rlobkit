package rust.rlobkit

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * Entry point of a bubble conversation. A second native activity instance
 * cannot exist in one process (winit allows a single event loop), so the
 * bubble forwards its deep link into the running app instead of hosting its
 * own copy of the UI.
 */
class BubbleActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val forward = Intent(intent).apply {
            setClass(this@BubbleActivity, RlobKitMainActivity::class.java)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        }
        startActivity(forward)
        finish()
    }

    companion object {
        const val EXTRA_BUBBLE = "rust.rlobkit.BUBBLE"
    }
}
