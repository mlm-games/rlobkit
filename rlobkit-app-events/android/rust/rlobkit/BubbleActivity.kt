package rust.rlobkit

import android.app.Activity
import android.content.Intent
import android.os.Bundle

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
