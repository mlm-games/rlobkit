//! Room notifications posted through [`NotificationHelper`](crate) on Android.

/// Post (or replace) the notification tagged with `room_id`.
#[allow(clippy::too_many_arguments)]
pub fn post_room(
    title: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    vibrate: bool,
    number: i32,
) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    post_impl(title, body, room_id, deep_link, vibrate, number);
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = (title, body, room_id, deep_link, vibrate, number);
    }
}

/// Cancel the notification tagged with `room_id`, if any.
pub fn cancel_room(room_id: &str) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    cancel_impl(room_id);
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = room_id;
    }
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn post_impl(title: &str, body: &str, room_id: &str, deep_link: &str, vibrate: bool, number: i32) {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let tag = env.new_string(room_id)?;
        let title = env.new_string(title)?;
        let body = env.new_string(body)?;
        let deep_link = env.new_string(deep_link)?;
        env.call_static_method(
            jni_str!("rust/rlobkit/NotificationHelper"),
            jni_str!("post"),
            jni_sig!(
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZI)Z"
            ),
            &[
                JValue::Object(&context),
                JValue::Object(&tag.into()),
                JValue::Object(&title.into()),
                JValue::Object(&body.into()),
                JValue::Object(&deep_link.into()),
                JValue::Bool(vibrate as _),
                JValue::Int(number),
            ],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("rlobkit_app_events::notifications: post failed: {error}");
    }
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn cancel_impl(room_id: &str) {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let tag = env.new_string(room_id)?;
        env.call_static_method(
            jni_str!("rust/rlobkit/NotificationHelper"),
            jni_str!("cancel"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(&context), JValue::Object(&tag.into())],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("rlobkit_app_events::notifications: cancel failed: {error}");
    }
}
