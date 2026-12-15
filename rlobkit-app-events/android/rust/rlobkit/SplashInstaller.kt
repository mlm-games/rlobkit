package rust.rlobkit

import android.app.Activity
import androidx.core.splashscreen.SplashScreen

internal object SplashInstaller {
    fun install(
        activity: Activity,
        keepOnScreenCondition: SplashScreen.KeepOnScreenCondition,
    ) {
        SplashScreen.installSplashScreen(activity)
            .setKeepOnScreenCondition(keepOnScreenCondition)
    }
}
