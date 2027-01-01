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

/// Post a conversation notification (MessagingStyle, long-lived conversation
/// shortcut, and bubble metadata when `bubble_class` names a loadable
/// activity and bubbles are allowed). Falls back to a plain notification
/// on older Android versions.
#[allow(clippy::too_many_arguments)]
pub fn post_room_conversation(
    title: &str,
    sender: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    bubble_class: &str,
    vibrate: bool,
    number: i32,
) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    post_conversation_impl(
        title,
        sender,
        body,
        room_id,
        deep_link,
        bubble_class,
        vibrate,
        number,
        None,
        None,
        None,
        None,
        true,
        true,
        None,
        None,
    );
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = (
            title,
            sender,
            body,
            room_id,
            deep_link,
            bubble_class,
            vibrate,
            number,
        );
    }
}

/// Post a conversation notification with cached room and sender avatar images.
#[allow(clippy::too_many_arguments)]
pub fn post_room_conversation_with_icons(
    title: &str,
    sender: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    bubble_class: &str,
    vibrate: bool,
    number: i32,
    room_avatar: Option<&[u8]>,
    sender_avatar: Option<&[u8]>,
) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    post_conversation_impl(
        title,
        sender,
        body,
        room_id,
        deep_link,
        bubble_class,
        vibrate,
        number,
        None,
        room_avatar,
        sender_avatar,
        None,
        true,
        true,
        None,
        None,
    );
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = (
            title,
            sender,
            body,
            room_id,
            deep_link,
            bubble_class,
            vibrate,
            number,
            room_avatar,
            sender_avatar,
        );
    }
}

/// Post a conversation notification with cached icons plus caller-supplied
/// self identity and conversation grouping. `self_name` is used for the
/// `MessagingStyle` self person so replies render under the account name;
/// pass `None` to fall back to `title`. `group_conversation` controls whether
/// the conversation title is shown (normally `false` for DMs).
#[allow(clippy::too_many_arguments)]
pub fn post_room_conversation_with_identity(
    title: &str,
    sender: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    bubble_class: &str,
    vibrate: bool,
    number: i32,
    image: Option<&[u8]>,
    room_avatar: Option<&[u8]>,
    sender_avatar: Option<&[u8]>,
    self_name: Option<&str>,
    group_conversation: bool,
    sound: bool,
    media_uri: Option<&str>,
    media_mime: Option<&str>,
) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    post_conversation_impl(
        title,
        sender,
        body,
        room_id,
        deep_link,
        bubble_class,
        vibrate,
        number,
        image,
        room_avatar,
        sender_avatar,
        self_name,
        group_conversation,
        sound,
        media_uri,
        media_mime,
    );
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = (
            title,
            sender,
            body,
            room_id,
            deep_link,
            bubble_class,
            vibrate,
            number,
            image,
            room_avatar,
            sender_avatar,
            self_name,
            group_conversation,
            sound,
            media_uri,
            media_mime,
        );
    }
}

/// Cancel the notification tagged with `room_id`, keeping it alive in
/// suppressed form when it is a bubbled conversation notification.
pub fn cancel_room_keep_bubbled(room_id: &str) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    cancel_conversation_impl(room_id, true);
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = room_id;
    }
}

/// Whether the launcher supports pinned home-screen shortcuts.
pub fn can_pin_shortcut() -> bool {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    {
        can_pin_shortcut_impl()
    }
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        false
    }
}

/// Ask the launcher to pin a home-screen shortcut opening `deep_link` in
/// `activity_class`. Returns false when unsupported or rejected.
pub fn pin_shortcut(room_id: &str, label: &str, deep_link: &str, activity_class: &str) -> bool {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    {
        pin_shortcut_impl(room_id, label, deep_link, activity_class, None)
    }
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = (room_id, label, deep_link, activity_class);
        false
    }
}

/// Ask the launcher to pin a shortcut with a cached room avatar image.
pub fn pin_shortcut_with_icon(
    room_id: &str,
    label: &str,
    deep_link: &str,
    activity_class: &str,
    icon: Option<&[u8]>,
) -> bool {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    {
        pin_shortcut_impl(room_id, label, deep_link, activity_class, icon)
    }
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = (room_id, label, deep_link, activity_class, icon);
        false
    }
}

/// Whether the user allows bubbles for this app on this device.
pub fn can_bubble() -> bool {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    {
        can_bubble_impl()
    }
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        false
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

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
#[allow(clippy::too_many_arguments)]
fn post_conversation_impl(
    title: &str,
    sender: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    bubble_class: &str,
    vibrate: bool,
    number: i32,
    image: Option<&[u8]>,
    room_avatar: Option<&[u8]>,
    sender_avatar: Option<&[u8]>,
    self_name: Option<&str>,
    group_conversation: bool,
    sound: bool,
    media_uri: Option<&str>,
    media_mime: Option<&str>,
) {
    use jni::objects::JObject;
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let tag = env.new_string(room_id)?;
        let title = env.new_string(title)?;
        let sender = env.new_string(sender)?;
        let body = env.new_string(body)?;
        let deep_link = env.new_string(deep_link)?;
        let bubble_class = env.new_string(bubble_class)?;
        let self_name = self_name.map(|value| env.new_string(value)).transpose()?;
        let image_array = image
            .map(|bytes| env.byte_array_from_slice(bytes))
            .transpose()?;
        let room_array = room_avatar
            .map(|bytes| env.byte_array_from_slice(bytes))
            .transpose()?;
        let sender_array = sender_avatar
            .map(|bytes| env.byte_array_from_slice(bytes))
            .transpose()?;
        let null = JObject::null();
        let image_ref: &JObject = image_array.as_ref().map_or(&null, |a| a.as_ref());
        let room_ref: &JObject = room_array.as_ref().map_or(&null, |a| a.as_ref());
        let sender_ref: &JObject = sender_array.as_ref().map_or(&null, |a| a.as_ref());
        let self_ref: &JObject = self_name.as_ref().map_or(&null, |s| s.as_ref());
        let media_uri = media_uri.map(|value| env.new_string(value)).transpose()?;
        let media_mime = media_mime.map(|value| env.new_string(value)).transpose()?;
        let media_uri_ref: &JObject = media_uri.as_ref().map_or(&null, |s| s.as_ref());
        let media_mime_ref: &JObject = media_mime.as_ref().map_or(&null, |s| s.as_ref());
        env.call_static_method(
            jni_str!("rust/rlobkit/NotificationHelper"),
            jni_str!("postConversationWithIdentity"),
            jni_sig!(
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZI[B[B[BLjava/lang/String;ZZLjava/lang/String;Ljava/lang/String;)Z"
            ),
            &[
                JValue::Object(&context),
                JValue::Object(&tag.into()),
                JValue::Object(&title.into()),
                JValue::Object(&sender.into()),
                JValue::Object(&body.into()),
                JValue::Object(&deep_link.into()),
                JValue::Object(&bubble_class.into()),
                JValue::Bool(vibrate as _),
                JValue::Int(number),
                JValue::Object(image_ref),
                JValue::Object(room_ref),
                JValue::Object(sender_ref),
                JValue::Object(self_ref),
                JValue::Bool(group_conversation as _),
                JValue::Bool(sound as _),
                JValue::Object(media_uri_ref),
                JValue::Object(media_mime_ref),
            ],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("rlobkit_app_events::notifications: post conversation failed: {error}");
    }
}

/// Post (or replace) a conversation notification with a media preview shown
/// as the large icon.
#[allow(clippy::too_many_arguments)]
pub fn post_conversation_with_image(
    title: &str,
    sender: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    bubble_class: &str,
    vibrate: bool,
    number: i32,
    image: &[u8],
) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    post_conversation_with_image_impl(
        title,
        sender,
        body,
        room_id,
        deep_link,
        bubble_class,
        vibrate,
        number,
        image,
    );
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = (
            title,
            sender,
            body,
            room_id,
            deep_link,
            bubble_class,
            vibrate,
            number,
            image,
        );
    }
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
#[allow(clippy::too_many_arguments)]
fn post_conversation_with_image_impl(
    title: &str,
    sender: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    bubble_class: &str,
    vibrate: bool,
    number: i32,
    image: &[u8],
) {
    post_conversation_impl(
        title,
        sender,
        body,
        room_id,
        deep_link,
        bubble_class,
        vibrate,
        number,
        Some(image),
        None,
        None,
        None,
        true,
        true,
        None,
        None,
    );
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn cancel_conversation_impl(room_id: &str, keep_bubbled: bool) {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let tag = env.new_string(room_id)?;
        env.call_static_method(
            jni_str!("rust/rlobkit/NotificationHelper"),
            jni_str!("cancelConversation"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Z)V"),
            &[
                JValue::Object(&context),
                JValue::Object(&tag.into()),
                JValue::Bool(keep_bubbled as _),
            ],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("rlobkit_app_events::notifications: cancel conversation failed: {error}");
    }
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn can_pin_shortcut_impl() -> bool {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let value = env.call_static_method(
            jni_str!("rust/rlobkit/NotificationHelper"),
            jni_str!("canPinShortcut"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(&context)],
        )?;
        env.exception_catch()?;
        Ok(value.z()?)
    });
    result.unwrap_or(false)
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn pin_shortcut_impl(
    room_id: &str,
    label: &str,
    deep_link: &str,
    activity_class: &str,
    icon: Option<&[u8]>,
) -> bool {
    use jni::objects::JObject;
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let room_id = env.new_string(room_id)?;
        let label = env.new_string(label)?;
        let deep_link = env.new_string(deep_link)?;
        let activity_class = env.new_string(activity_class)?;
        let icon_array = icon
            .map(|bytes| env.byte_array_from_slice(bytes))
            .transpose()?;
        let null = JObject::null();
        let icon_ref: &JObject = icon_array.as_ref().map_or(&null, |a| a.as_ref());
        let value = env.call_static_method(
            jni_str!("rust/rlobkit/NotificationHelper"),
            jni_str!("pinShortcutWithIcon"),
            jni_sig!(
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[B)Z"
            ),
            &[
                JValue::Object(&context),
                JValue::Object(&room_id.into()),
                JValue::Object(&label.into()),
                JValue::Object(&deep_link.into()),
                JValue::Object(&activity_class.into()),
                JValue::Object(icon_ref),
            ],
        )?;
        env.exception_catch()?;
        Ok(value.z()?)
    });
    result.unwrap_or(false)
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn can_bubble_impl() -> bool {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let value = env.call_static_method(
            jni_str!("rust/rlobkit/NotificationHelper"),
            jni_str!("canBubble"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(&context)],
        )?;
        env.exception_catch()?;
        Ok(value.z()?)
    });
    result.unwrap_or(false)
}

/// An action the user took on a posted notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationAction {
    MarkRead,
    Dismiss,
    DeclineCall,
}

type ActionHandler = dyn Fn(&str, NotificationAction) + Send + Sync;

static ACTION_HANDLER: std::sync::OnceLock<
    std::sync::Mutex<Option<std::sync::Arc<ActionHandler>>>,
> = std::sync::OnceLock::new();

/// Register what notification actions should do with the room id. The handler
/// runs on the thread that delivers the Android broadcast.
pub fn set_on_notification_action(
    handler: impl Fn(&str, NotificationAction) + Send + Sync + 'static,
) {
    let slot = ACTION_HANDLER.get_or_init(|| std::sync::Mutex::new(None));
    *slot.lock().unwrap_or_else(|error| error.into_inner()) = Some(std::sync::Arc::new(handler));
}

/// Called by the Android action receiver with the intent's action string.
pub fn dispatch_notification_action(room_id: &str, action: &str) {
    let action = match action {
        "org.mlm.rlobkit.MARK_READ" => NotificationAction::MarkRead,
        "org.mlm.rlobkit.DISMISS" => NotificationAction::Dismiss,
        "org.mlm.rlobkit.DECLINE_CALL" => NotificationAction::DeclineCall,
        _ => return,
    };
    let handler = ACTION_HANDLER.get().and_then(|slot| {
        slot.lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    });
    if let Some(handler) = handler {
        handler(room_id, action);
    }
}

/// Post (or replace) a ringing-call notification for `room_id`.
pub fn post_call(title: &str, body: &str, room_id: &str, deep_link: &str, vibrate: bool) {
    post_call_with_options(title, body, room_id, deep_link, vibrate, false, true);
}

/// Post a ringing-call notification with optional full-screen intent and sound.
pub fn post_call_with_options(
    title: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    vibrate: bool,
    full_screen: bool,
    sound: bool,
) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    post_call_impl(title, body, room_id, deep_link, vibrate, full_screen, sound);
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = (title, body, room_id, deep_link, vibrate, full_screen, sound);
    }
}

/// Cancel the ringing-call notification tagged with `room_id`.
pub fn cancel_call(room_id: &str) {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    cancel_call_impl(room_id);
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = room_id;
    }
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn post_call_impl(
    title: &str,
    body: &str,
    room_id: &str,
    deep_link: &str,
    vibrate: bool,
    full_screen: bool,
    sound: bool,
) {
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
            jni_str!("postCall"),
            jni_sig!(
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZZZ)Z"
            ),
            &[
                JValue::Object(&context),
                JValue::Object(&tag.into()),
                JValue::Object(&title.into()),
                JValue::Object(&body.into()),
                JValue::Object(&deep_link.into()),
                JValue::Bool(vibrate as _),
                JValue::Bool(full_screen as _),
                JValue::Bool(sound as _),
            ],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("rlobkit_app_events::notifications: post call failed: {error}");
    }
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn cancel_call_impl(room_id: &str) {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let result = jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let tag = env.new_string(room_id)?;
        env.call_static_method(
            jni_str!("rust/rlobkit/NotificationHelper"),
            jni_str!("cancelCall"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(&context), JValue::Object(&tag.into())],
        )?;
        env.exception_catch()?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("rlobkit_app_events::notifications: cancel call failed: {error}");
    }
}

static REPLY_CALLBACK: std::sync::Mutex<
    Option<std::sync::Arc<dyn Fn(String, String) + Send + Sync>>,
> = std::sync::Mutex::new(None);

pub fn set_on_notification_reply(callback: impl Fn(String, String) + Send + Sync + 'static) {
    *REPLY_CALLBACK.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::sync::Arc::new(callback));
}

pub fn dispatch_notification_reply(room_id: &str, text: &str) {
    let cb = REPLY_CALLBACK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(cb) = cb {
        cb(room_id.to_owned(), text.to_owned());
    }
}
