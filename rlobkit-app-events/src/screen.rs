//! Screen behavior while a call is showing.
//!
//! Calls keep the display awake, and while audio is on the earpiece the
//! proximity sensor turns it off when the phone is against the ear.

/// Keep the screen on (Android `FLAG_KEEP_SCREEN_ON`) until disabled.
pub fn set_keep_screen_on(on: bool) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    call("setKeepScreenOn", on);
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    let _ = on;
}

/// Turn the screen off while something is near the proximity sensor.
pub fn set_proximity_screen_off(on: bool) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    call("setProximityScreenOff", on);
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    let _ = on;
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn call(method: &str, on: bool) {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};

    let _ = jni_min_helper::jni_with_env(|env| {
        let args = [JValue::Bool(on as _)];
        match method {
            "setKeepScreenOn" => {
                env.call_static_method(
                    jni_str!("rust/rlobkit/RlobKitMainActivity"),
                    jni_str!("setKeepScreenOn"),
                    jni_sig!("(Z)V"),
                    &args,
                )?;
            }
            _ => {
                env.call_static_method(
                    jni_str!("rust/rlobkit/RlobKitMainActivity"),
                    jni_str!("setProximityScreenOff"),
                    jni_sig!("(Z)V"),
                    &args,
                )?;
            }
        }
        env.exception_catch()?;
        Ok(())
    });
}
