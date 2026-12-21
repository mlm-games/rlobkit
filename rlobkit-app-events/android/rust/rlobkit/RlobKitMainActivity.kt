package rust.rlobkit

import android.app.NativeActivity
import android.app.PictureInPictureParams
import android.app.WallpaperManager
import android.content.ComponentName
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.Process
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.util.Log
import android.util.Rational
import android.view.KeyEvent
import android.view.RoundedCorner
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsAnimation
import android.view.WindowInsetsController
import android.view.WindowManager
import android.window.BackEvent
import android.window.OnBackAnimationCallback
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher

import java.io.File
import java.lang.ref.WeakReference

/**
 * Shared NativeActivity subclass used by all rlobkit-based apps.
 *
 * Handles:
 * - Incoming ACTION_VIEW / ACTION_SEND / ACTION_SEND_MULTIPLE intents
 * - Window insets, IME, cutouts and gesture areas (nativeOnWindowInsets)
 * - The dynamic theme palette (nativeOnTheme); light/dark comes from winit
 * - Memory pressure (nativeOnMemoryPressure); the lifecycle comes from winit
 * - Back invocation and the predictive-back gesture (nativeOnBack, nativeOnBackEvent)
 * - System bars and the edge-to-edge policy, re-applied on request (refreshSystemBars)
 * - Device vibration on request from the native side (rumble / rumbleStop)
 *
 * Every `external fun` here is optional: a host app may package this Activity
 * without linking the crate that provides the symbols. Each call site therefore
 * tolerates `UnsatisfiedLinkError` rather than assuming the library is present.
 *
 * Reference this activity in your Cargo.toml:
 *
 *   [[package.metadata.android.application.activity]]
 *   name = "rust.rlobkit.RlobKitMainActivity"
 *   exported = true
 *   launch_mode = "singleTask"
 */
open class RlobKitMainActivity : NativeActivity() {
    private var wallpaperColorsListener: WallpaperManager.OnColorsChangedListener? = null
    private var backCallback: OnBackInvokedCallback? = null
    private var backHandled = false
    private var backGestureInProgress = false
    private var pendingBackHandled: Boolean? = null
    private var imeAnimationProgress = 0f

    override fun onCreate(savedInstanceState: Bundle?) {
        try {
            SplashInstaller.install(this) { splashKeepOnScreen }
        } catch (t: Throwable) {
            Log.w(TAG, "splash screen install failed", t)
        }
        super.onCreate(savedInstanceState)
        liveActivities.add(WeakReference(this))
        current = liveActivities.last()
        RlobKitIntentBridge.capture(intent, contentResolver, filesDir)
        loadLibraryForJni()
        setupWindowInsetsListener()
        setupImeAnimationListener()
        applyBackHandled(desiredBackHandled)
        applySystemBars()
        pushAppearance()
        watchWallpaperColors()
    }

    override fun onResume() {
        super.onResume()
        applySystemBars()
    }

    override fun onDestroy() {
        proximityLock?.let { if (it.isHeld) it.release() }
        proximityLock = null
        unwatchWallpaperColors()
        if (Build.VERSION.SDK_INT >= 33) releaseBackHandling()
        // android-activity's native destroy callback waits for the Rust thread
        // to stop, but winit 0.30 never exits its Android loop on
        // MainEvent::Destroy. Calling super would block the main thread forever,
        // leaving the next launch stuck on the splash. A native activity that is
        // being destroyed has no state left to keep; end the process instead.
        liveActivities.removeAll { it.get() == null || it.get() === this }
        current = liveActivities.lastOrNull()
        if (liveActivities.isEmpty() && isFinishing) {
            Process.killProcess(Process.myPid())
        }
    }

    override fun onPictureInPictureModeChanged(
        isInPictureInPictureMode: Boolean,
        newConfig: Configuration,
    ) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        try {
            nativePipChanged(isInPictureInPictureMode)
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        pushAppearance()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) applySystemBars()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        reportMemoryPressure(level)
    }

    @Deprecated("Superseded by onTrimMemory, which Android still calls first")
    override fun onLowMemory() {
        super.onLowMemory()
        reportMemoryPressure(TRIM_MEMORY_COMPLETE)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        RlobKitIntentBridge.capture(intent, contentResolver, filesDir)
        setIntent(Intent(Intent.ACTION_MAIN))
        try {
            nativeOnIntentQueued()
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    /**
     * Loads the app's native library so the JNI entry points below resolve.
     *
     * `UnsatisfiedLinkError` is an `Error`, not an `Exception`, so it has to be
     * caught explicitly: a plain `catch (e: Exception)` would let a missing or
     * mismatched library take down the Activity.
     */
    private fun loadLibraryForJni() {
        ensureNativeLibrary(this)
    }

    /**
     * Reports memory pressure to the native side, tolerating its absence.
     *
     * The Activity lifecycle and window focus are deliberately not reported:
     * winit already delivers those, and two sources for them could disagree.
     */
    private fun reportMemoryPressure(level: Int) {
        try {
            nativeOnMemoryPressure(level)
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    /**
     * Applies the window policy the native side owns: which bars are visible,
     * whether the app draws behind them, and the bar icon contrast.
     */
    private fun applySystemBars() {
        val bars = nativeBarState()
        val statusVisible = bars[0]
        val navigationVisible = bars[1]
        val lightIcons = bars[2]
        // 0 disabled, 1 enabled, 2 immersive; see EdgeToEdgeMode.
        val edgeToEdge = try {
            nativeEdgeToEdge()
        } catch (_: UnsatisfiedLinkError) {
            EDGE_TO_EDGE_ENABLED
        }
        val hideBars = edgeToEdge == EDGE_TO_EDGE_IMMERSIVE
        val drawBehindBars = edgeToEdge != EDGE_TO_EDGE_DISABLED

        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(!drawBehindBars)
            if (drawBehindBars && Build.VERSION.SDK_INT >= 28) {
                window.attributes.layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
            val controller = window.insetsController ?: return
            val statusVisibleNow = statusVisible && !hideBars
            val navigationVisibleNow = navigationVisible && !hideBars
            val hidden = (if (statusVisibleNow) 0 else WindowInsets.Type.statusBars()) or
                (if (navigationVisibleNow) 0 else WindowInsets.Type.navigationBars())
            if (hidden != 0) {
                controller.hide(hidden)
                controller.systemBarsBehavior =
                    WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            } else {
                controller.show(WindowInsets.Type.systemBars())
            }
            val appearanceMask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            controller.setSystemBarsAppearance(if (lightIcons) 0 else appearanceMask, appearanceMask)
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = legacySystemUiVisibility(
                statusVisible, navigationVisible, lightIcons, drawBehindBars, hideBars,
            )
        }
    }

    @Suppress("DEPRECATION")
    private fun legacySystemUiVisibility(
        statusVisible: Boolean,
        navigationVisible: Boolean,
        lightIcons: Boolean,
        drawBehindBars: Boolean,
        hideBars: Boolean,
    ): Int {
        val immersiveFlags = if (hideBars) {
            View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
        } else {
            0
        }
        val layoutFlags = if (drawBehindBars) {
            View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
                View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
        } else {
            View.SYSTEM_UI_FLAG_LAYOUT_STABLE
        }
        val barFlags = (if (statusVisible || hideBars) 0 else View.SYSTEM_UI_FLAG_FULLSCREEN) or
            (if (navigationVisible || hideBars) 0 else View.SYSTEM_UI_FLAG_HIDE_NAVIGATION)
        val iconFlags = if (lightIcons) {
            0
        } else {
            View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or
                (if (Build.VERSION.SDK_INT >= 26) View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR else 0)
        }
        return layoutFlags or barFlags or iconFlags or immersiveFlags
    }

    /**
     * Pushes every inset region an edge-to-edge layout needs.
     *
     * The older branch cannot report cutouts, gesture areas or per-region
     * visibility, so those go across as zero and unset rather than guessed.
     */
    private fun setupWindowInsetsListener() {
        if (Build.VERSION.SDK_INT >= 30) {
            window.decorView.setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(WindowInsets.Type.systemBars())
                val ime = insets.getInsets(WindowInsets.Type.ime())
                val cutout = insets.getInsets(WindowInsets.Type.displayCutout())
                val gestures = insets.getInsets(WindowInsets.Type.systemGestures())
                val mandatory = insets.getInsets(WindowInsets.Type.mandatorySystemGestures())
                val tappable = insets.getInsets(WindowInsets.Type.tappableElement())
                val cornerRadius = if (Build.VERSION.SDK_INT >= 31) {
                    insets.getRoundedCorner(RoundedCorner.POSITION_TOP_LEFT)?.radius?.toFloat() ?: 0f
                } else {
                    0f
                }
                try {
                    nativeOnWindowInsets(
                        bars.top.toFloat(), bars.bottom.toFloat(),
                        bars.left.toFloat(), bars.right.toFloat(),
                        ime.bottom.toFloat(),
                        cutout.left, cutout.top, cutout.right, cutout.bottom,
                        gestures.left, gestures.top, gestures.right, gestures.bottom,
                        mandatory.left, mandatory.top, mandatory.right, mandatory.bottom,
                        tappable.left, tappable.top, tappable.right, tappable.bottom,
                        visibility(insets, WindowInsets.Type.statusBars()),
                        visibility(insets, WindowInsets.Type.navigationBars()),
                        visibility(insets, WindowInsets.Type.ime()),
                        visibility(insets, WindowInsets.Type.captionBar()),
                        imeAnimationProgress,
                        cornerRadius,
                    )
                } catch (_: UnsatisfiedLinkError) {
                }
                view.onApplyWindowInsets(insets)
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.setOnApplyWindowInsetsListener { view, insets ->
                val bottom = insets.systemWindowInsetBottom
                try {
                    nativeOnWindowInsets(
                        insets.systemWindowInsetTop.toFloat(), bottom.toFloat(),
                        insets.systemWindowInsetLeft.toFloat(), insets.systemWindowInsetRight.toFloat(),
                        bottom.toFloat(),
                        0, 0, 0, 0,
                        0, 0, 0, 0,
                        0, 0, 0, 0,
                        0, 0, 0, 0,
                        VISIBILITY_UNSET, VISIBILITY_UNSET, VISIBILITY_UNSET, VISIBILITY_UNSET,
                        0f,
                        0f,
                    )
                } catch (_: UnsatisfiedLinkError) {
                }
                view.onApplyWindowInsets(insets)
            }
        }
    }

    /**
     * Reports the keyboard's animation so the native side can move its input
     * field with the keyboard instead of jumping when it settles.
     *
     * The listener returns the insets unchanged: this observes the animation, it
     * does not drive it.
     */
    private fun setupImeAnimationListener() {
        if (Build.VERSION.SDK_INT < 30) return
        window.decorView.setWindowInsetsAnimationCallback(
            object : WindowInsetsAnimation.Callback(
                WindowInsetsAnimation.Callback.DISPATCH_MODE_CONTINUE_ON_SUBTREE,
            ) {
                override fun onPrepare(animation: WindowInsetsAnimation) {
                    if (animation.typeMask and WindowInsets.Type.ime() != 0) {
                        imeAnimationProgress = 0f
                    }
                }

                override fun onProgress(
                    insets: WindowInsets,
                    runningAnimations: MutableList<WindowInsetsAnimation>,
                ): WindowInsets {
                    val imeAnimation = runningAnimations.firstOrNull {
                        it.typeMask and WindowInsets.Type.ime() != 0
                    }
                    if (imeAnimation != null) {
                        imeAnimationProgress = imeAnimation.interpolatedFraction
                    }
                    return insets
                }

                override fun onEnd(animation: WindowInsetsAnimation) {
                    if (animation.typeMask and WindowInsets.Type.ime() != 0) {
                        imeAnimationProgress = 0f
                        // onProgress does not re-dispatch insets, so ask for a
                        // fresh pass to publish the settled IME height.
                        window.decorView.requestApplyInsets()
                    }
                }
            },
        )
    }

    /**
     * Wires back invocation, preferring the predictive-back APIs.
     *
     * The callback is registered only while the native side reports that it
     * would handle back. With nothing registered the system plays its own
     * back-to-home animation, which is the correct behaviour at a root screen.
     *
     * From Android 14 the callback implements [OnBackAnimationCallback], so the
     * platform reports the gesture's start, progress and cancellation before it
     * invokes. Android 13 gets the invocation only.
     */
    private fun installBackHandling() {
        if (Build.VERSION.SDK_INT < 33 || backCallback != null) return
        val callback: OnBackInvokedCallback = if (Build.VERSION.SDK_INT >= 34) {
            object : OnBackAnimationCallback {
                override fun onBackStarted(event: BackEvent) {
                    backGestureInProgress = true
                    dispatchBackEvent(EVENT_STARTED, 0f, event.swipeEdge, event.touchY)
                }

                override fun onBackProgressed(event: BackEvent) {
                    dispatchBackEvent(EVENT_PROGRESS, event.progress.coerceIn(0f, 1f), event.swipeEdge, event.touchY)
                }

                override fun onBackCancelled() {
                    backGestureInProgress = false
                    dispatchBackEvent(EVENT_CANCELLED, 0f)
                    settleBackHandling()
                }

                override fun onBackInvoked() {
                    handleBack()
                }
            }
        } else {
            OnBackInvokedCallback { handleBack() }
        }
        backCallback = callback
        onBackInvokedDispatcher.registerOnBackInvokedCallback(
            OnBackInvokedDispatcher.PRIORITY_DEFAULT,
            callback,
        )
    }

    private fun releaseBackHandling() {
        backCallback?.let(onBackInvokedDispatcher::unregisterOnBackInvokedCallback)
        backCallback = null
    }

    private fun applyBackHandled(handled: Boolean) {
        if (isFinishing || isDestroyed) return
        if (backGestureInProgress) {
            pendingBackHandled = handled
            return
        }
        if (backHandled == handled) return
        backHandled = handled
        if (Build.VERSION.SDK_INT < 33) return
        if (handled) installBackHandling() else releaseBackHandling()
    }

    private fun settleBackHandling() {
        val pending = pendingBackHandled ?: return
        pendingBackHandled = null
        applyBackHandled(pending)
    }

    private fun dispatchBackEvent(phase: Int, progress: Float, edge: Int = SWIPE_EDGE_LEFT, touchY: Float = 0f) {
        try {
            nativeOnBackEvent(phase, progress, edge, touchY)
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    /**
     * Asks the native side what back should do and carries it out.
     *
     * An unlinked library, or no registered handler, propagates to the platform
     * so the Activity finishes as it otherwise would.
     */
    private fun handleBack() {
        backGestureInProgress = false
        val outcome = try {
            nativeOnBack()
        } catch (_: UnsatisfiedLinkError) {
            BACK_PROPAGATE
        }
        // Every outcome ends the gesture, including the one that leaves the
        // Activity, or the native side would keep the last drag progress.
        dispatchBackEvent(EVENT_INVOKED, 1f)
        if (outcome != BACK_CONSUMED && outcome != BACK_CROSS_ACTIVITY) finish()
        settleBackHandling()
    }

    private fun shareOrOpenFile(path: String, mime: String, open: Boolean, subject: String? = null) {
        val uri = insertIntoMediaStore(File(path), mime) ?: return
        val type = mime.ifBlank { "application/octet-stream" }
        val intent = if (open) {
            Intent(Intent.ACTION_VIEW).setDataAndType(uri, type)
        } else {
            Intent(Intent.ACTION_SEND).apply {
                setType(type)
                putExtra(Intent.EXTRA_STREAM, uri)
                if (!subject.isNullOrEmpty()) putExtra(Intent.EXTRA_SUBJECT, subject)
            }
        }
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            startActivity(if (open) intent else Intent.createChooser(intent, null))
        } catch (_: Exception) {
        }
    }

    private fun insertIntoMediaStore(file: File, mime: String): Uri? {
        val collection = when {
            mime.startsWith("image/") -> MediaStore.Images.Media.EXTERNAL_CONTENT_URI
            mime.startsWith("video/") -> MediaStore.Video.Media.EXTERNAL_CONTENT_URI
            else -> MediaStore.Files.getContentUri("external")
        }
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val relative = if (mime.startsWith("video/")) "Movies/Sages" else "Pictures/Sages"
                put(MediaStore.MediaColumns.RELATIVE_PATH, relative)
            }
        }
        val uri = contentResolver.insert(collection, values) ?: return null
        return try {
            val out = contentResolver.openOutputStream(uri)
            if (out == null) {
                contentResolver.delete(uri, null, null)
                return null
            }
            out.use { stream ->
                file.inputStream().use { input -> input.copyTo(stream) }
            }
            uri
        } catch (_: Exception) {
            contentResolver.delete(uri, null, null)
            null
        }
    }

    /**
     * Hardware and pre-Android-13 back keys, routed through the same native
     * decision as the gesture. Below 13 the callback does not exist, so this is
     * the only path; above it, it keeps a hardware keyboard consistent.
     */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (event.keyCode == KeyEvent.KEYCODE_BACK && backHandled) {
            if (event.action == KeyEvent.ACTION_UP && !event.isCanceled) {
                handleBack()
            }
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    /**
     * Hands the system's light/dark mode and, where Android publishes one, the
     * dynamic palette to the native side.
     *
     * The mode is pushed on every Android version. The palette needs Android 12,
     * so below that a null array tells the native side there is none rather than
     * leaving it to infer one from a missing value.
     */
    private fun pushAppearance() {
        val dynamicAvailable = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
        val palette = if (dynamicAvailable) {
            try {
                DynamicTheme.build(resources, DynamicTheme.isNight(resources.configuration))
            } catch (t: Throwable) {
                Log.w(TAG, "dynamic theme unavailable", t)
                null
            }
        } else {
            null
        }
        try {
            nativeOnTheme(dynamicAvailable, palette)
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    private fun watchWallpaperColors() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || wallpaperColorsListener != null) return
        val listener = WallpaperManager.OnColorsChangedListener { _, _ ->
            runOnUiThread { pushAppearance() }
        }
        WallpaperManager.getInstance(applicationContext)
            .addOnColorsChangedListener(listener, Handler(Looper.getMainLooper()))
        wallpaperColorsListener = listener
    }

    private fun unwatchWallpaperColors() {
        val listener = wallpaperColorsListener ?: return
        wallpaperColorsListener = null
        WallpaperManager.getInstance(applicationContext)
            .removeOnColorsChangedListener(listener)
    }

    external fun nativeOnWindowInsets(
        topPx: Float, bottomPx: Float,
        leftPx: Float, rightPx: Float,
        imeBottomPx: Float,
        cutoutLeft: Int, cutoutTop: Int, cutoutRight: Int, cutoutBottom: Int,
        gestureLeft: Int, gestureTop: Int, gestureRight: Int, gestureBottom: Int,
        mandatoryGestureLeft: Int, mandatoryGestureTop: Int,
        mandatoryGestureRight: Int, mandatoryGestureBottom: Int,
        tappableLeft: Int, tappableTop: Int, tappableRight: Int, tappableBottom: Int,
        statusVisible: Int, navigationVisible: Int, imeVisible: Int, captionVisible: Int,
        imeAnimationProgress: Float,
        cornerRadiusPx: Float,
    )

    external fun nativeOnTheme(dynamicAvailable: Boolean, palette: ByteArray?)

    /** Memory pressure; the Activity lifecycle comes from winit instead. */
    external fun nativeOnMemoryPressure(level: Int)

    external fun nativeOnBack(): Int

    /** Predictive-back gesture phases, forwarded to the native side.
     *  `edge` is Android's `SWIPE_EDGE_LEFT` / `SWIPE_EDGE_RIGHT`, and
     *  `touchY` is the finger's window Y in px. */
    external fun nativeOnBackEvent(phase: Int, progress: Float, edge: Int, touchY: Float)

    external fun nativeStatusBarVisible(): Boolean

    external fun nativeNavigationBarVisible(): Boolean

    external fun nativeLightBarIcons(): Boolean

    external fun nativeEdgeToEdge(): Int

    external fun nativePipChanged(active: Boolean)

    /**
     * An intent record was just written to the queue; wakes the native side so
     * it can drain it. Optional, like every other external here.
     */
    external fun nativeOnIntentQueued()

    /** `WindowInsets.isVisible` as the wire values the native side expects. */
    private fun visibility(insets: WindowInsets, typeMask: Int): Int = when {
        Build.VERSION.SDK_INT < 30 -> VISIBILITY_UNSET
        insets.isVisible(typeMask) -> VISIBILITY_VISIBLE
        else -> VISIBILITY_HIDDEN
    }

    /**
     * The bar state the native side owns, defaulting to both bars visible with
     * light icons if the library has no symbol.
     */
    private fun nativeBarState(): BooleanArray =
        try {
            booleanArrayOf(
                nativeStatusBarVisible(),
                nativeNavigationBarVisible(),
                nativeLightBarIcons(),
            )
        } catch (_: UnsatisfiedLinkError) {
            booleanArrayOf(true, true, true)
        }

    companion object {
        private const val TAG = "RlobKitMainActivity"

        // Mirrors rlobkit_app_events::system_bars::EdgeToEdgeMode.
        private const val EDGE_TO_EDGE_DISABLED = 0
        private const val EDGE_TO_EDGE_ENABLED = 1
        private const val EDGE_TO_EDGE_IMMERSIVE = 2

        // Mirrors rlobkit_app_events::back::BackOutcome.
        private const val BACK_CONSUMED = 0
        private const val BACK_PROPAGATE = 1
        private const val BACK_CROSS_ACTIVITY = 2

        // Mirrors rlobkit_app_events::back::EVENT_*.
        private const val EVENT_STARTED = 0
        private const val EVENT_PROGRESS = 1
        private const val EVENT_CANCELLED = 2
        private const val EVENT_INVOKED = 3

        // Mirrors rlobkit_app_events::back::SwipeEdge, and Android's own
        // SWIPE_EDGE_* values (which the SDK does not expose to apps).
        private const val SWIPE_EDGE_LEFT = 0
        private const val SWIPE_EDGE_RIGHT = 1

        // Mirrors rlobkit_app_events::insets::RegionVisibility.
        private const val VISIBILITY_VISIBLE = 0
        private const val VISIBILITY_HIDDEN = 1
        private const val VISIBILITY_UNSET = 2

        private const val TRIM_MEMORY_COMPLETE = 80

        @Volatile
        private var current: WeakReference<RlobKitMainActivity>? = null

        private val liveActivities = mutableListOf<WeakReference<RlobKitMainActivity>>()

        /**
         * Whether the splash screen must stay up. Starts true; the native
         * side clears it after the first presented frame, or when the app
         * signals it is ready. Mirrors
         * rlobkit_app_events::splash::set_keep_on_screen.
         */
        @Volatile
        private var splashKeepOnScreen = true

        @JvmStatic
        fun setSplashKeepOnScreen(keep: Boolean) {
            splashKeepOnScreen = keep
        }

        /** JNI-callable: toggles FLAG_SECURE on the main window. */
        @JvmStatic
        fun setSecureFlag(secure: Boolean) {
            val activity = current?.get() ?: return
            activity.runOnUiThread {
                if (secure) {
                    activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                } else {
                    activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                }
            }
        }

        /** JNI-callable from any thread; the View tree is only read on the UI thread. */
        @JvmStatic
        fun accessibilityHostView(): View? {
            val activity = current?.get() ?: return null
            if (Looper.myLooper() == Looper.getMainLooper()) {
                return findAccessibilityHost(activity.window.decorView)
            }
            val latch = java.util.concurrent.CountDownLatch(1)
            val result = java.util.concurrent.atomic.AtomicReference<View?>(null)
            activity.runOnUiThread {
                result.set(findAccessibilityHost(activity.window.decorView))
                latch.countDown()
            }
            latch.await(500, java.util.concurrent.TimeUnit.MILLISECONDS)
            return result.get()
        }

        private fun findAccessibilityHost(view: View): View? {
            findSurfaceView(view)?.let { return it }
            findByClassName(view, "NativeContentView")?.let { return it }
            return null
        }

        private fun findSurfaceView(view: View): SurfaceView? {
            if (view is SurfaceView) return view
            if (view is ViewGroup) {
                for (i in 0 until view.childCount) {
                    findSurfaceView(view.getChildAt(i))?.let { return it }
                }
            }
            return null
        }

        private fun findByClassName(view: View, suffix: String): View? {
            if (view.javaClass.name.endsWith(suffix)) return view
            if (view is ViewGroup) {
                for (i in 0 until view.childCount) {
                    findByClassName(view.getChildAt(i), suffix)?.let { return it }
                }
            }
            return null
        }

        /**
         * Whether the native side would handle back. Kept here as well as on
         * the instance so a call made before the Activity exists is applied
         * when it is created.
         */
        @Volatile
        private var desiredBackHandled = false

        /**
         * Registers or releases the back callback. Callable from any thread;
         * `false` leaves the system's own back-to-home animation in place.
         */
        @JvmStatic
        fun setBackHandled(handled: Boolean) {
            desiredBackHandled = handled
            current?.get()?.let { activity ->
                activity.runOnUiThread { activity.applyBackHandled(handled) }
            }
        }

        /**
         * Finishes the Activity when a back gesture was registered as handled
         * but nothing consumed it by the time it committed.
         */
        /**
         * Enters Picture-in-Picture with an optional aspect ratio, in raw
         * pixels. Returns false when no Activity is available or the platform
         * does not support PiP.
         */
        private var proximityLock: PowerManager.WakeLock? = null

        /**
         * Loads the app's native library so JNI entry points resolve. Receivers
         * can start a fresh process, so they must call this before any
         * `external fun`.
         */
        @JvmStatic
        fun ensureNativeLibrary(context: Context) {
            val libName = try {
                val info = context.packageManager.getActivityInfo(
                    ComponentName(context, RlobKitMainActivity::class.java),
                    PackageManager.GET_META_DATA,
                )
                info.metaData?.getString("android.app.lib_name") ?: "main"
            } catch (e: Exception) {
                Log.e(TAG, "cannot read lib_name from the manifest", e)
                "main"
            }
            try {
                System.loadLibrary(libName)
            } catch (e: UnsatisfiedLinkError) {
                Log.e(TAG, "loadLibrary($libName) failed; native calls are inert", e)
            } catch (e: Exception) {
                Log.e(TAG, "loadLibrary($libName) failed", e)
            }
        }

        /** Keep the screen on while a call is showing. Any thread. */
        @JvmStatic
        fun setKeepScreenOn(on: Boolean) {
            current?.get()?.let { activity ->
                activity.runOnUiThread {
                    if (on) {
                        activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    } else {
                        activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    }
                }
            }
        }

        /**
         * Turn the screen off while the phone is against the ear, via the
         * proximity wake lock. Any thread.
         */
        @JvmStatic
        fun setProximityScreenOff(on: Boolean) {
            val activity = current?.get() ?: return
            activity.runOnUiThread {
                if (on) {
                    if (proximityLock == null) {
                        val manager =
                            activity.getSystemService(Context.POWER_SERVICE) as PowerManager
                        if (manager.isWakeLockLevelSupported(
                                PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK
                            )
                        ) {
                            proximityLock =
                                manager.newWakeLock(
                                    PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK,
                                    "sages:call"
                                ).apply { setReferenceCounted(false) }
                        }
                    }
                    proximityLock?.acquire()
                } else {
                    proximityLock?.let { if (it.isHeld) it.release() }
                }
            }
        }

        @JvmStatic
        fun enterPip(width: Int, height: Int): Boolean {
            val activity = current?.get() ?: return false
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
            val builder = PictureInPictureParams.Builder()
            if (width > 0 && height > 0) {
                builder.setAspectRatio(Rational(width, height))
            }
            activity.runOnUiThread {
                try {
                    activity.enterPictureInPictureMode(builder.build())
                } catch (e: Exception) {
                    Log.w(TAG, "enterPip failed", e)
                }
            }
            return true
        }

        @JvmStatic
        fun finishActivity() {
            current?.get()?.let { activity ->
                activity.runOnUiThread { activity.finish() }
            }
        }

        /** Shares [path] via the system share sheet (MediaStore URI). Any thread. */
        @JvmStatic
        fun shareFile(path: String, mime: String) {
            shareFile(path, mime, null)
        }

        @JvmStatic
        fun shareFile(path: String, mime: String, subject: String?) {
            current?.get()?.let { activity ->
                activity.runOnUiThread { activity.shareOrOpenFile(path, mime, open = false, subject) }
            }
        }

        /** Opens [path] in the default viewer for [mime]. Any thread. */
        @JvmStatic
        fun openFile(path: String, mime: String) {
            current?.get()?.let { activity ->
                activity.runOnUiThread { activity.shareOrOpenFile(path, mime, open = true) }
            }
        }

        /**
         * Re-applies the system-bar state the native side owns. Callable from
         * any thread; the call itself does not change the state.
         */
        @JvmStatic
        fun refreshSystemBars() {
            val activity = current?.get() ?: return
            activity.runOnUiThread { activity.applySystemBars() }
        }

        /**
         * Fires the device vibrator for `millis` at `amplitude` (1..255).
         * Android has a single device vibrator shared by every gamepad, so
         * this is device-wide haptics rather than per-pad rumble. Callable
         * from any thread; a call before the Activity exists is a no-op.
         */
        @JvmStatic
        fun rumble(millis: Long, amplitude: Int) {
            val activity = current?.get() ?: return
            if (millis <= 0) return
            activity.runOnUiThread {
                try {
                    val vibrator = deviceVibrator(activity) ?: return@runOnUiThread
                    if (Build.VERSION.SDK_INT >= 26) {
                        vibrator.vibrate(VibrationEffect.createOneShot(millis, amplitude.coerceIn(1, 255)))
                    } else {
                        // Pre-26 has no VibrationEffect and no amplitude control.
                        @Suppress("DEPRECATION")
                        vibrator.vibrate(millis)
                    }
                } catch (e: Exception) {
                    // A throw would reach the JNI caller or the UI thread's
                    // uncaught handler; missing VIBRATE permission lands here.
                    Log.w(TAG, "vibrate failed", e)
                }
            }
        }

        /**
         * Cancels any vibration [rumble] started. Same threading and
         * pre-Activity rules as [rumble].
         */
        @JvmStatic
        fun rumbleStop() {
            val activity = current?.get() ?: return
            activity.runOnUiThread {
                try {
                    val vibrator = deviceVibrator(activity) ?: return@runOnUiThread
                    vibrator.cancel()
                } catch (e: Exception) {
                    Log.w(TAG, "rumbleStop failed", e)
                }
            }
        }

        /**
         * Blocks screenshots, screen recording and the app-switcher preview
         * while enabled. Callable from any thread; a call before the
         * Activity exists is a no-op.
         */
        @JvmStatic
        fun setScreenSecurity(enabled: Boolean) {
            val activity = current?.get() ?: return
            activity.runOnUiThread {
                try {
                    if (enabled) {
                        activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                    } else {
                        activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                    }
                } catch (e: Exception) {
                    Log.w(TAG, "setScreenSecurity failed", e)
                }
            }
        }

        @Suppress("DEPRECATION")
        private fun deviceVibrator(activity: RlobKitMainActivity): Vibrator? =
            if (Build.VERSION.SDK_INT >= 31) {
                activity.getSystemService(VibratorManager::class.java)?.defaultVibrator
            } else {
                activity.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
            }
    }
}