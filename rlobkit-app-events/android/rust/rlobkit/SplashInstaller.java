package rust.rlobkit;

import android.app.Activity;

import androidx.core.splashscreen.SplashScreen;

public final class SplashInstaller {
    private SplashInstaller() {
    }

    public static void install(
        Activity activity,
        SplashScreen.KeepOnScreenCondition keepOnScreenCondition
    ) {
        SplashScreen.installSplashScreen(activity)
            .setKeepOnScreenCondition(keepOnScreenCondition);
    }
}
