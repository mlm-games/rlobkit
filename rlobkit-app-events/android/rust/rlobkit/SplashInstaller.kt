package rust.rlobkit

import android.app.Activity
import androidx.core.splashscreen.SplashScreen

internal object SplashInstaller {
    // Reflective: kotlinc under cargo-rapk cannot resolve the companion
    // @JvmStatic installSplashScreen from the core-splashscreen jar,
    // although javac and the runtime both see it.
    fun install(
        activity: Activity,
        keepOnScreenCondition: SplashScreen.KeepOnScreenCondition,
    ) {
        val splashScreen = SplashScreen::class.java
            .getMethod("installSplashScreen", Activity::class.java)
            .invoke(null, activity)
        splashScreen.javaClass
            .getMethod("setKeepOnScreenCondition", SplashScreen.KeepOnScreenCondition::class.java)
            .invoke(splashScreen, keepOnScreenCondition)
    }
}
