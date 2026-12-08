package rust.rlobkit

import android.content.Context
import org.unifiedpush.android.connector.UnifiedPush

object UnifiedPushBridge {
    private const val PREFS = "rlobkit_push"
    private const val KEY_ENDPOINT = "endpoint_default"
    private const val INSTANCE = "default"

    @JvmStatic
    fun distributors(ctx: Context): Array<String> = try {
        UnifiedPush.getDistributors(ctx)
            .map { pkg ->
                val label = try {
                    ctx.packageManager.getApplicationLabel(
                        ctx.packageManager.getApplicationInfo(pkg, 0)
                    ).toString()
                } catch (t: Throwable) {
                    pkg
                }
                "$pkg|$label"
            }
            .toTypedArray()
    } catch (t: Throwable) {
        emptyArray()
    }

    @JvmStatic
    fun savedDistributor(ctx: Context): String = try {
        UnifiedPush.getSavedDistributor(ctx) ?: ""
    } catch (t: Throwable) {
        ""
    }

    @JvmStatic
    fun selectDistributor(ctx: Context, pkg: String): Boolean = try {
        val target = UnifiedPush.getDistributors(ctx)
            .firstOrNull { it == pkg }
        if (target == null) {
            false
        } else {
            UnifiedPush.saveDistributor(ctx, target)
            UnifiedPush.register(ctx, INSTANCE)
            true
        }
    } catch (t: Throwable) {
        false
    }

    @JvmStatic
    fun register(ctx: Context) {
        try {
            UnifiedPush.register(ctx, INSTANCE)
        } catch (t: Throwable) {
            // Registration is retried by the app's own lifecycle hooks.
        }
    }

    @JvmStatic
    fun endpoint(ctx: Context): String = try {
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_ENDPOINT, "") ?: ""
    } catch (t: Throwable) {
        ""
    }

    @JvmStatic
    fun saveEndpoint(ctx: Context, url: String) {
        try {
            ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_ENDPOINT, url)
                .apply()
        } catch (t: Throwable) {
            // The in-Rust endpoint cache still has the value for this run.
        }
    }
}
