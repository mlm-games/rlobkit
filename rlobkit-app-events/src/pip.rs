//! Picture-in-Picture mode for the app's main activity.
//!
//! The window is resized and scaled by the system while in PiP, which the
//! renderer follows through its normal surface resize path. Only the entry
//! point and the current mode are exposed; leaving PiP is a system gesture.

use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Whether the app is currently in Picture-in-Picture mode.
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Ask the system to put the app into Picture-in-Picture mode.
///
/// `aspect_ratio` is the preferred (width, height) of the PiP window; `None`
/// lets the system choose from the current bounds. Returns false when the
/// request could not be made (no Activity, unsupported version, or not a
/// non-Android host).
pub fn enter(aspect_ratio: Option<(u32, u32)>) -> bool {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    {
        enter_impl(aspect_ratio)
    }
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = aspect_ratio;
        false
    }
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn enter_impl(aspect_ratio: Option<(u32, u32)>) -> bool {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};

    let (width, height) = aspect_ratio
        .map(|(width, height)| (width as i32, height as i32))
        .unwrap_or((0, 0));
    jni_min_helper::jni_with_env(|env| {
        env.call_static_method(
            jni_str!("rust/rlobkit/RlobKitMainActivity"),
            jni_str!("enterPip"),
            jni_sig!("(II)Z"),
            &[JValue::Int(width), JValue::Int(height)],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// Record a mode change reported by the Activity.
pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Relaxed);
}
