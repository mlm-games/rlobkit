package rust.rlobkit

import android.app.Activity
import android.content.Intent
import android.os.Bundle

class BubbleActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val forward = Intent(this, RlobKitMainActivity::class.java).apply {
            action = Intent.ACTION_VIEW
            data = intent.data
            putExtra(EXTRA_BUBBLE, true)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        }
        startActivity(forward)
        finish()
    }

    companion object {
        const val EXTRA_BUBBLE = "rust.rlobkit.BUBBLE"
    }
}
