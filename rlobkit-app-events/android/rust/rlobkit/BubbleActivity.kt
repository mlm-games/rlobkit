package rust.rlobkit

/**
 * Host of a bubble conversation: a full native activity instance of its own,
 * launched into a separate document task so a bubble never reuses (or clears)
 * the task of the app that is already open.
 */
class BubbleActivity : RlobKitMainActivity() {
    companion object {
        const val EXTRA_BUBBLE = "rust.rlobkit.BUBBLE"
    }
}
