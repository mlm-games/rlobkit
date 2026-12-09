//! Splash screen keep-on-screen control through the shared Activity.

/// Hold the splash screen on screen, or let it exit. The compat splash
/// installed in `RlobKitMainActivity.onCreate` polls this flag; nothing
/// happens off Android or without the `jni-bridge` feature (the platform
/// theme splash still auto-dismisses on the first drawn frame).
pub fn set_keep_on_screen(keep: bool) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    post_keep_on_screen(keep);
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    let _ = keep;
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn post_keep_on_screen(keep: bool) {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        env.call_static_method(
            jni_str!("rust/rlobkit/RlobKitMainActivity"),
            jni_str!("setSplashKeepOnScreen"),
            jni_sig!("(Z)V"),
            &[JValue::Bool(keep)],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(e) = result {
        log::warn!("rlobkit_app_events::splash: set_keep_on_screen failed: {e}");
    }
}
