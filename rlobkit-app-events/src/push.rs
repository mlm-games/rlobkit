//! UnifiedPush distributor discovery, registration, and the wake callback.

use std::sync::{Arc, Mutex};

use crate::subscriber::Subscriber;

/// A UnifiedPush distributor app found on the device.
#[derive(Clone, Debug)]
pub struct Distributor {
    pub package: String,
    pub name: String,
}

static MESSAGE_SUBSCRIBER: Subscriber<()> = Subscriber::new();
static MESSAGE_PAYLOAD_CALLBACK: Mutex<Option<Arc<dyn Fn(String) + Send + Sync>>> =
    Mutex::new(None);
static ENDPOINT: Mutex<Option<String>> = Mutex::new(None);
static ENDPOINT_CALLBACK: Mutex<Option<Arc<dyn Fn(String) + Send + Sync>>> = Mutex::new(None);

fn lock_endpoint() -> std::sync::MutexGuard<'static, Option<String>> {
    ENDPOINT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn set_endpoint(endpoint: String) {
    *lock_endpoint() = Some(endpoint.clone());
    let callback = ENDPOINT_CALLBACK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if let Some(callback) = callback {
        callback(endpoint);
    }
}

/// Register the callback invoked when a push message arrives. The callback
/// runs on the JNI delivery thread; forward it to the app's own event loop.
pub fn set_on_push_message(callback: impl Fn() + Send + Sync + 'static) {
    MESSAGE_SUBSCRIBER.set(move |_| callback());
}

/// Register the callback invoked with the raw push message payload when a
/// push message arrives. Like [`set_on_push_message`], this runs on the JNI
/// delivery thread; forward it to the app's own event loop.
pub fn set_on_push_payload_message(callback: impl Fn(String) + Send + Sync + 'static) {
    *MESSAGE_PAYLOAD_CALLBACK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(callback));
}

/// Register the callback invoked whenever the distributor assigns (or
/// reassigns) this app's endpoint URL.
pub fn set_on_endpoint(callback: impl Fn(String) + Send + Sync + 'static) {
    *ENDPOINT_CALLBACK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(callback));
}

/// The endpoint the saved distributor assigned to this app, when known.
pub fn endpoint() -> Option<String> {
    if let Some(endpoint) = lock_endpoint().clone() {
        return Some(endpoint);
    }
    let stored = bridge_endpoint()?;
    if stored.is_empty() {
        return None;
    }
    *lock_endpoint() = Some(stored.clone());
    Some(stored)
}

/// Distributors installed on this device.
pub fn distributors() -> Vec<Distributor> {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    {
        bridge_distributors()
    }
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        Vec::new()
    }
}

/// The distributor package previously selected, when any.
pub fn selected_distributor() -> Option<String> {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    {
        bridge_saved_distributor().filter(|saved| !saved.is_empty())
    }
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        None
    }
}

/// Persist `package` as the distributor and register with it.
pub fn select_distributor(package: &str) -> bool {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    {
        bridge_select_distributor(package)
    }
    #[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
    {
        let _ = package;
        false
    }
}

/// (Re)register with the saved distributor.
pub fn register() {
    #[cfg(all(feature = "jni-bridge", target_os = "android"))]
    bridge_register();
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn with_bridge<R>(
    f: impl FnOnce(&mut jni::Env<'_>, &jni::objects::JObject<'_>) -> Result<R, jni::errors::Error>,
) -> Option<R> {
    jni_min_helper::jni_with_env(|env| {
        let context = env.new_local_ref(jni_min_helper::android_context())?;
        let result = f(env, &context);
        env.exception_catch()?;
        result
    })
    .ok()
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn bridge_distributors() -> Vec<Distributor> {
    use jni::objects::{JString, JValue};
    use jni::{jni_sig, jni_str};
    let Some(entries) = with_bridge(|env, context| {
        let array = env.call_static_method(
            jni_str!("rust/rlobkit/UnifiedPushBridge"),
            jni_str!("distributors"),
            jni_sig!("(Landroid/content/Context;)[Ljava/lang/String;"),
            &[JValue::Object(context)],
        )?;
        let array: jni::objects::JObjectArray<'_, jni::objects::JObject<'_>> = unsafe {
            jni::objects::JObjectArray::<jni::objects::JObject<'_>>::from_raw(
                env,
                array.l()?.as_raw(),
            )
        };
        let len = env.get_array_length(&array)?;
        let mut out = Vec::new();
        for index in 0..len {
            let element: jni::objects::JObject<'_> =
                env.get_object_array_element(&array, index as usize)?;
            let value = unsafe { JString::from_raw(env, element.as_raw()) };
            let text: String = String::from(env.get_string(&value)?);
            if let Some((package, name)) = text.split_once('|') {
                out.push(Distributor {
                    package: package.to_string(),
                    name: name.to_string(),
                });
            }
        }
        Ok(out)
    }) else {
        return Vec::new();
    };
    entries
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn bridge_saved_distributor() -> Option<String> {
    use jni::objects::{JString, JValue};
    use jni::{jni_sig, jni_str};
    with_bridge(|env, context| {
        let saved = env.call_static_method(
            jni_str!("rust/rlobkit/UnifiedPushBridge"),
            jni_str!("savedDistributor"),
            jni_sig!("(Landroid/content/Context;)Ljava/lang/String;"),
            &[JValue::Object(context)],
        )?;
        let saved = unsafe { JString::from_raw(env, saved.l()?.as_raw()) };
        Ok(String::from(env.get_string(&saved)?))
    })
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn bridge_select_distributor(package: &str) -> bool {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    with_bridge(|env, context| {
        let pkg = env.new_string(package)?;
        let selected = env.call_static_method(
            jni_str!("rust/rlobkit/UnifiedPushBridge"),
            jni_str!("selectDistributor"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Z"),
            &[JValue::Object(context), JValue::Object(&pkg.into())],
        )?;
        Ok(selected.z()?)
    })
    .unwrap_or(false)
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn bridge_register() {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let _ = with_bridge(|env, context| {
        env.call_static_method(
            jni_str!("rust/rlobkit/UnifiedPushBridge"),
            jni_str!("register"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(context)],
        )?;
        Ok::<(), jni::errors::Error>(())
    });
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
fn bridge_endpoint() -> Option<String> {
    use jni::objects::{JString, JValue};
    use jni::{jni_sig, jni_str};
    with_bridge(|env, context| {
        let stored = env.call_static_method(
            jni_str!("rust/rlobkit/UnifiedPushBridge"),
            jni_str!("endpoint"),
            jni_sig!("(Landroid/content/Context;)Ljava/lang/String;"),
            &[JValue::Object(context)],
        )?;
        let stored = unsafe { JString::from_raw(env, stored.l()?.as_raw()) };
        Ok(String::from(env.get_string(&stored)?))
    })
}

#[cfg(not(all(feature = "jni-bridge", target_os = "android")))]
fn bridge_endpoint() -> Option<String> {
    None
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
#[unsafe(no_mangle)]
pub extern "system" fn Java_rust_rlobkit_UnifiedPushReceiver_nativeOnMessage(
    mut env: jni::EnvUnowned,
    _this: jni::sys::jobject,
    message: jni::sys::jbyteArray,
) -> jni::sys::jboolean {
    use jni::objects::JByteArray;
    let mut handled = false;
    let _ = env.with_env(|env| {
        if !message.is_null() {
            let array = unsafe { JByteArray::from_raw(env, message) };
            let bytes = env.convert_byte_array(&array)?;
            let payload = String::from_utf8_lossy(&bytes).into_owned();
            let callback = MESSAGE_PAYLOAD_CALLBACK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            if let Some(callback) = callback {
                callback(payload);
                handled = true;
            }
        }
        Ok::<(), jni::errors::Error>(())
    });
    let legacy = MESSAGE_SUBSCRIBER.notify(());
    if handled || legacy {
        jni::sys::JNI_TRUE
    } else {
        jni::sys::JNI_FALSE
    }
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
#[unsafe(no_mangle)]
pub extern "system" fn Java_rust_rlobkit_UnifiedPushReceiver_nativeOnEndpoint(
    mut env: jni::EnvUnowned,
    _this: jni::sys::jobject,
    endpoint: jni::sys::jstring,
) {
    use jni::objects::JString;
    let _ = env.with_env(|env| {
        let endpoint = unsafe { JString::from_raw(env, endpoint) };
        let endpoint: String = String::from(env.get_string(&endpoint)?);
        set_endpoint(endpoint);
        Ok::<(), jni::errors::Error>(())
    });
}
