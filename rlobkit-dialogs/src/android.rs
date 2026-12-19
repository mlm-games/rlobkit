use crate::RlobKitMode;
use crate::picker::{OpenDirectoryOptions, OpenFileOptions, SaveFileOptions};
use bytes::Bytes;
use jni::{
    Env, EnvUnowned,
    errors::Error as JniError,
    jni_sig, jni_str,
    objects::{JByteArray, JObject, JObjectArray, JString, JValue},
    refs::Global,
};
use jni_min_helper::{android_context, jni_with_env};
use rlobkit_core::{PlatformDirectory, PlatformFile, RlobKitError, set_android_io};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

const EXTRA_OPEN_FD: &str = "rust.rlobkit.extra.OPEN_FD";

const SLOT_OPEN_SINGLE: i32 = 1;
const SLOT_OPEN_MULTI: i32 = 2;
const SLOT_OPEN_DIRECTORY: i32 = 3;
const SLOT_CREATE_DOCUMENT: i32 = 4;
const SLOT_CAPTURE_PHOTO: i32 = 5;
const SLOT_CAMERA_PERMISSION: i32 = 6;
const SLOT_DEVICE_CREDENTIAL: i32 = 7;
const SLOT_NOTIFICATION_PERMISSION: i32 = 8;
const SLOT_RECORD_AUDIO_PERMISSION: i32 = 9;
const SLOT_LOCAL_NETWORK_PERMISSION: i32 = 10;

static NEXT_REQUEST_CODE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// A request code that is never reused, so a result from an abandoned
/// activity cannot satisfy a later request. The low bits keep the flow's
/// slot readable by the helper activity.
fn next_request_code(slot: i32) -> i32 {
    let sequence = NEXT_REQUEST_CODE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 3000;
    sequence * 16 + (slot & 0xF)
}

const EXTRA_REQUEST_CAMERA_PERMISSION: &str = "rust.rlobkit.extra.REQUEST_CAMERA_PERMISSION";
const EXTRA_REQUEST_DEVICE_CREDENTIAL: &str = "rust.rlobkit.extra.REQUEST_DEVICE_CREDENTIAL";
const EXTRA_REQUEST_PERMISSION: &str = "rust.rlobkit.extra.REQUEST_PERMISSION";
const EXTRA_CREDENTIAL_TITLE: &str = "rust.rlobkit.extra.CREDENTIAL_TITLE";
const EXTRA_CREDENTIAL_SUBTITLE: &str = "rust.rlobkit.extra.CREDENTIAL_SUBTITLE";

const ACTION_IMAGE_CAPTURE: &str = "android.media.action.IMAGE_CAPTURE";
const EXTRA_OUTPUT: &str = "output";

const RESULT_OK: i32 = -1;
const WAIT_TIMEOUT: Duration = Duration::from_secs(120);

const FLAG_GRANT_READ_URI_PERMISSION: i32 = 1;
const FLAG_GRANT_WRITE_URI_PERMISSION: i32 = 2;
const FLAG_GRANT_PERSISTABLE_URI_PERMISSION: i32 = 64;
const FLAG_GRANT_PREFIX_URI_PERMISSION: i32 = 128;
const FLAG_ACTIVITY_NEW_TASK: i32 = 0x10000000;

const EXTRA_ALLOW_MULTIPLE: &str = "android.intent.extra.ALLOW_MULTIPLE";
const EXTRA_MIME_TYPES: &str = "android.intent.extra.MIME_TYPES";
const EXTRA_TITLE: &str = "android.intent.extra.TITLE";

const ACTION_OPEN_DOCUMENT: &str = "android.intent.action.OPEN_DOCUMENT";
const ACTION_OPEN_DOCUMENT_TREE: &str = "android.intent.action.OPEN_DOCUMENT_TREE";
const ACTION_CREATE_DOCUMENT: &str = "android.intent.action.CREATE_DOCUMENT";
const CATEGORY_OPENABLE: &str = "android.intent.category.OPENABLE";

const RLOBKIT_HELPER_LAUNCH_ACTION: &str = "rust.rlobkit.action.LAUNCH_PICKER";
const RLOBKIT_HELPER_ACTIVITY_NAME: &str = "rust.rlobkit.RlobKitPickerActivity";
const RLOBKIT_EXTRA_TARGET_INTENT: &str = "rust.rlobkit.extra.TARGET_INTENT";
const RLOBKIT_EXTRA_REQUEST_CODE: &str = "rust.rlobkit.extra.REQUEST_CODE";

#[derive(Default)]
struct PendingRequest {
    request_code: Option<i32>,
    result: Option<ActivityResult>,
}

#[derive(Debug, Clone)]
struct ActivityResult {
    result_code: i32,
    data_uri: Option<String>,
    clip_uris: Vec<String>,
    grant_flags: i32,
    open_fd: Option<i32>,
}

/// Published by the host and plugin `.so`s so both share one pending state.
/// The value is the address of a leaked `(Mutex<PendingRequest>, Condvar)`.
#[unsafe(no_mangle)]
pub static RLOBKIT_PENDING_STATE: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

fn pending_state() -> &'static (Mutex<PendingRequest>, Condvar) {
    if let Some(shared) = shared_pending_state() {
        return shared;
    }
    static STATE: OnceLock<(Mutex<PendingRequest>, Condvar)> = OnceLock::new();
    STATE.get_or_init(|| (Mutex::new(PendingRequest::default()), Condvar::new()))
}

fn pending_state_slot() -> Option<&'static std::sync::atomic::AtomicUsize> {
    static SLOT: OnceLock<&'static std::sync::atomic::AtomicUsize> = OnceLock::new();
    if let Some(slot) = SLOT.get() {
        return Some(*slot);
    }
    #[cfg(target_family = "unix")]
    {
        unsafe extern "C" {
            fn dlsym(handle: *mut core::ffi::c_void, symbol: *const core::ffi::c_char)
            -> *mut core::ffi::c_void;
        }
        // RTLD_DEFAULT is the null handle on Android.
        let handle: *mut core::ffi::c_void = core::ptr::null_mut();
        let name = c"RLOBKIT_PENDING_STATE";
        // SAFETY: the symbol is exported by this crate, so a hit names a
        // valid AtomicUsize; a miss returns null, which is handled below.
        let found = unsafe { dlsym(handle, name.as_ptr()) };
        if found.is_null() {
            // Not cached: another .so may export the symbol later.
            return None;
        }
        let slot = unsafe { &*(found as *const std::sync::atomic::AtomicUsize) };
        return Some(*SLOT.get_or_init(|| slot));
    }
    #[cfg(not(target_family = "unix"))]
    {
        None
    }
}

fn shared_pending_state() -> Option<&'static (Mutex<PendingRequest>, Condvar)> {
    let ptr = pending_state_slot()?.load(std::sync::atomic::Ordering::SeqCst);
    if ptr == 0 {
        return None;
    }
    // SAFETY: the pointer was set by init_shared_pending_state() which
    // Box::leak'd the allocation, so it is valid for the lifetime of the process.
    Some(unsafe { &*(ptr as *const (Mutex<PendingRequest>, Condvar)) })
}

fn saver_fd_state() -> &'static Mutex<HashMap<String, (i32, std::time::Instant)>> {
    static STATE: OnceLock<Mutex<HashMap<String, (i32, std::time::Instant)>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// How long a writable fd waits for its document to be written before it is
/// closed. A save that is never written must not hold the fd forever.
const SAVER_FD_TTL: std::time::Duration = std::time::Duration::from_secs(300);

fn close_raw_fd(fd: i32) {
    if fd < 0 {
        return;
    }
    unsafe {
        let _ = std::fs::File::from_raw_fd(fd);
    }
}

fn stash_writable_fd_for_uri(uri: &str, fd: i32) {
    if fd < 0 {
        return;
    }

    if let Ok(mut map) = saver_fd_state().lock() {
        let now = std::time::Instant::now();
        let stale: Vec<String> = map
            .iter()
            .filter(|(_, (_, at))| now.duration_since(*at) > SAVER_FD_TTL)
            .map(|(key, _)| key.clone())
            .collect();
        for key in stale {
            if let Some((old_fd, _)) = map.remove(&key) {
                close_raw_fd(old_fd);
            }
        }
        if let Some((old_fd, _)) = map.insert(uri.to_string(), (fd, now)) {
            close_raw_fd(old_fd);
        }
        log::info!("rlobkit-dialogs: stashed writable fd for uri={uri}");
    } else {
        close_raw_fd(fd);
        log::warn!("rlobkit-dialogs: failed to stash writable fd for uri={uri}");
    }
}

pub fn take_writable_fd_for_uri(uri: &str) -> Option<i32> {
    let mut map = saver_fd_state().lock().ok()?;
    let now = std::time::Instant::now();
    let stale: Vec<String> = map
        .iter()
        .filter(|(_, (_, at))| now.duration_since(*at) > SAVER_FD_TTL)
        .map(|(key, _)| key.clone())
        .collect();
    for key in stale {
        if let Some((fd, _)) = map.remove(&key) {
            close_raw_fd(fd);
        }
    }
    map.remove(uri).map(|(fd, _)| fd)
}

fn map_jni_error(error: JniError) -> RlobKitError {
    RlobKitError::AndroidJni(format!("{error}"))
}

fn with_android_env<T>(
    f: impl FnOnce(&mut Env<'_>) -> Result<T, JniError>,
) -> Result<T, RlobKitError> {
    jni_with_env(f).map_err(map_jni_error)
}

fn annotate_jni_error(env: &mut Env<'_>, stage: &'static str, error: JniError) -> JniError {
    match error {
        JniError::JavaException => {
            let detail = match env.exception_catch() {
                Err(caught) => caught.to_string(),
                Ok(()) => "Java exception (no detail available)".to_string(),
            };
            log::error!("rlobkit-dialogs: JNI stage {stage} failed: {detail}");
            JniError::MethodNotFound {
                name: stage.to_string(),
                sig: detail,
            }
        }
        other => {
            log::error!("rlobkit-dialogs: JNI stage {stage} failed: {other}");
            other
        }
    }
}

fn begin_request(request_code: i32) -> Result<(), RlobKitError> {
    let (lock, _) = pending_state();
    let mut guard = lock
        .lock()
        .map_err(|_| RlobKitError::UnsupportedOperation("Android picker lock poisoned".into()))?;

    if guard.request_code.is_some() {
        return Err(RlobKitError::UnsupportedOperation(
            "Another Android picker request is in progress".into(),
        ));
    }

    guard.request_code = Some(request_code);
    guard.result = None;
    log::info!("rlobkit-dialogs: begin_request code={request_code}");
    Ok(())
}

fn cancel_request() {
    let (lock, cvar) = pending_state();
    if let Ok(mut guard) = lock.lock() {
        log::warn!(
            "rlobkit-dialogs: cancel_request code={:?}",
            guard.request_code
        );
        guard.request_code = None;
        guard.result = None;
        cvar.notify_all();
    }
}

fn wait_for_result(request_code: i32) -> Result<ActivityResult, RlobKitError> {
    let (lock, cvar) = pending_state();
    let mut guard = lock
        .lock()
        .map_err(|_| RlobKitError::UnsupportedOperation("Android picker lock poisoned".into()))?;

    let deadline = Instant::now() + WAIT_TIMEOUT;

    loop {
        if let Some(result) = guard.result.take() {
            guard.request_code = None;
            log::info!("rlobkit-dialogs: got activity result code={request_code}");
            return Ok(result);
        }

        let now = Instant::now();
        if now >= deadline {
            guard.request_code = None;
            return Err(RlobKitError::UnsupportedOperation(
                "Timed out waiting for Android activity result from RlobKitPickerActivity".into(),
            ));
        }

        let timeout = deadline.saturating_duration_since(now);
        let (next_guard, _) = cvar.wait_timeout(guard, timeout).map_err(|_| {
            RlobKitError::UnsupportedOperation("Android picker condvar poisoned".into())
        })?;
        guard = next_guard;

        if guard.request_code != Some(request_code) {
            return Err(RlobKitError::UnsupportedOperation(
                "Android picker request state was reset unexpectedly".into(),
            ));
        }
    }
}

/// Register a helper-activity request that is about to be launched.
pub fn begin_helper_request(request_code: i32) -> Result<(), RlobKitError> {
    begin_request(request_code)
}

/// Wait for that request's activity result. Returns whether it succeeded.
pub fn wait_for_helper_result(request_code: i32) -> Result<bool, RlobKitError> {
    let result = wait_for_result(request_code)?;
    Ok(result.result_code == RESULT_OK)
}

/// Drop a helper request that was never launched.
pub fn cancel_helper_request() {
    cancel_request();
}


jni::bind_java_type! {
    ContentResolver => "android.content.ContentResolver",
    type_map = {
        Uri => "android.net.Uri",
    },
    methods {
        fn take_persistable_uri_permission(uri: Uri, flags: jint),
    }
}

jni::bind_java_type! {
    Intent => "android.content.Intent",
    type_map = {
        Uri => "android.net.Uri",
        ClipData => "android.content.ClipData",
    },
    constructors {
        fn new(action: JString),
    },
    methods {
        fn set_type(type_: JString) -> Intent,
        fn add_category(category: JString) -> Intent,
        fn put_extra_bool {
            name = "putExtra",
            sig = (name: JString, value: jboolean) -> Intent,
        },
        fn put_extra_string {
            name = "putExtra",
            sig = (name: JString, value: JString) -> Intent,
        },
        fn put_extra_string_array {
            name = "putExtra",
            sig = (name: JString, value: JString[]) -> Intent,
        },

        fn get_data() -> Uri,
        fn get_clip_data() -> ClipData,
        fn get_flags() -> jint,
    }
}

jni::bind_java_type! {
    Uri => "android.net.Uri",
    methods {
        fn to_java_string {
            name = "toString",
            sig = () -> JString,
        },
        static fn parse(text: JString) -> Uri,
    }
}

jni::bind_java_type! {
    ClipData => "android.content.ClipData",
    type_map = {
        ClipDataItem => "android.content.ClipData$Item",
    },
    methods {
        fn get_item_count() -> jint,
        fn get_item_at(index: jint) -> ClipDataItem,
    }
}

jni::bind_java_type! {
    ClipDataItem => "android.content.ClipData$Item",
    type_map = {
        Uri => "android.net.Uri",
    },
    methods {
        fn get_uri() -> Uri,
    }
}

fn current_context<'a>(env: &mut Env<'a>) -> Result<JObject<'a>, JniError> {
    env.new_local_ref(android_context())
}

fn string_array<'a>(
    env: &mut Env<'a>,
    values: &[&str],
) -> Result<JObjectArray<'a, JString<'a>>, JniError> {
    let array = JObjectArray::<JString>::new(env, values.len(), JString::null())?;
    for (idx, value) in values.iter().enumerate() {
        let value = JString::new(env, value)?;
        array.set_element(env, idx, value)?;
    }
    Ok(array)
}

fn put_mime_filters(
    env: &mut Env<'_>,
    intent: &Intent<'_>,
    mimes: &[&str],
) -> Result<(), JniError> {
    if mimes.is_empty() || (mimes.len() == 1 && mimes[0] == "*/*") {
        return Ok(());
    }

    let key = JString::new(env, EXTRA_MIME_TYPES)?;
    let values = string_array(env, mimes)?;
    let _ = intent.put_extra_string_array(env, key, values)?;
    Ok(())
}

/// Falls back to "application/octet-stream" if unknown.
fn mime_from_extension(extension: Option<&str>) -> String {
    match extension {
        Some(ext) => {
            let clean_ext = ext.trim_start_matches('.');
            if clean_ext.is_empty() {
                "application/octet-stream".to_string()
            } else {
                mime_guess::from_ext(clean_ext)
                    .first_or_octet_stream()
                    .to_string()
            }
        }
        None => "application/octet-stream".to_string(),
    }
}

fn helper_activity_available() -> bool {
    with_android_env(|env| {
        let context = env.new_local_ref(android_context())?;

        let package_name = env
            .call_method(
                &context,
                jni_str!("getPackageName"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )
            .map_err(|e| annotate_jni_error(env, "helper.package_name", e))?
            .l()
            .map_err(|e| annotate_jni_error(env, "helper.package_name.as_l", e))?;
        let package_name = JString::cast_local(env, package_name)?;
        let class_name = JString::new(env, RLOBKIT_HELPER_ACTIVITY_NAME)?;

        let component_name = env
            .new_object(
                jni_str!("android/content/ComponentName"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
                &[JValue::Object(&package_name), JValue::Object(&class_name)],
            )
            .map_err(|e| annotate_jni_error(env, "helper.component_name", e))?;

        let package_manager = env
            .call_method(
                &context,
                jni_str!("getPackageManager"),
                jni_sig!("()Landroid/content/pm/PackageManager;"),
                &[],
            )
            .map_err(|e| annotate_jni_error(env, "helper.package_manager", e))?
            .l()
            .map_err(|e| annotate_jni_error(env, "helper.package_manager.as_l", e))?;

        let activity_info = env.call_method(
            &package_manager,
            jni_str!("getActivityInfo"),
            jni_sig!("(Landroid/content/ComponentName;I)Landroid/content/pm/ActivityInfo;"),
            &[JValue::Object(&component_name), JValue::Int(0)],
        );

        match activity_info {
            Ok(info) => Ok(!info.l()?.is_null()),
            Err(JniError::JavaException) => {
                let _ = env.exception_catch();
                Ok(false)
            }
            Err(error) => Err(error),
        }
    })
    .unwrap_or(false)
}

pub fn helper_activity_available_for_host() -> bool {
    helper_activity_available()
}

fn best_effort_take_persistable_uri_permission(
    env: &mut Env<'_>,
    resolver: &JObject<'_>,
    uri: &JObject<'_>,
    flags: i32,
    content_uri: &str,
) {
    let grant_result = env.call_method(
        resolver,
        jni_str!("takePersistableUriPermission"),
        jni_sig!("(Landroid/net/Uri;I)V"),
        &[JValue::Object(uri), JValue::Int(flags)],
    );

    match grant_result {
        Ok(_) => {
            log::info!(
                "rlobkit-dialogs: took persistable URI permission for {} with flags=0x{:x}",
                content_uri,
                flags
            );
        }
        Err(JniError::JavaException) => {
            let detail = match env.exception_catch() {
                Err(caught) => caught.to_string(),
                Ok(()) => "Java exception (no detail available)".to_string(),
            };
            log::warn!(
                "rlobkit-dialogs: persistable URI permission unavailable for {}: {}",
                content_uri,
                detail
            );
        }
        Err(other) => {
            log::warn!(
                "rlobkit-dialogs: failed to request persistable URI permission for {}: {}",
                content_uri,
                other
            );
        }
    }
}

fn best_effort_grant_self_uri_permission(
    env: &mut Env<'_>,
    context: &JObject<'_>,
    uri: &JObject<'_>,
    flags: i32,
    content_uri: &str,
) {
    let mut rw_flags = flags & (FLAG_GRANT_READ_URI_PERMISSION | FLAG_GRANT_WRITE_URI_PERMISSION);
    if rw_flags == 0 {
        rw_flags = FLAG_GRANT_READ_URI_PERMISSION;
    }

    let package_name_obj = match env.call_method(
        context,
        jni_str!("getPackageName"),
        jni_sig!("()Ljava/lang/String;"),
        &[],
    ) {
        Ok(v) => match v.l() {
            Ok(obj) if !obj.is_null() => obj,
            _ => return,
        },
        _ => return,
    };

    let _ = env.call_method(
        context,
        jni_str!("grantUriPermission"),
        jni_sig!("(Ljava/lang/String;Landroid/net/Uri;I)V"),
        &[
            JValue::Object(&package_name_obj),
            JValue::Object(uri),
            JValue::Int(rw_flags),
        ],
    );

    log::info!(
        "rlobkit-dialogs: attempted grantUriPermission for {} flags=0x{:x}",
        content_uri,
        rw_flags
    );
}

fn build_helper_launch_intent<'a>(
    env: &mut Env<'a>,
    context: &JObject<'a>,
    target_intent: &Intent<'a>,
    request_code: i32,
) -> Result<Intent<'a>, JniError> {
    let action = JString::new(env, RLOBKIT_HELPER_LAUNCH_ACTION)?;
    let helper_intent = Intent::new(env, action)?;

    let package_name = env
        .call_method(
            context,
            jni_str!("getPackageName"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    let package_name = JString::cast_local(env, package_name)?;
    let class_name = JString::new(env, RLOBKIT_HELPER_ACTIVITY_NAME)?;

    let _ = env.call_method(
        &helper_intent,
        jni_str!("setClassName"),
        jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
        &[JValue::Object(&package_name), JValue::Object(&class_name)],
    )?;

    let key_target = JString::new(env, RLOBKIT_EXTRA_TARGET_INTENT)?;
    let _ = env.call_method(
        &helper_intent,
        jni_str!("putExtra"),
        jni_sig!("(Ljava/lang/String;Landroid/os/Parcelable;)Landroid/content/Intent;"),
        &[JValue::Object(&key_target), JValue::Object(target_intent)],
    )?;

    let grant_flags = FLAG_GRANT_READ_URI_PERMISSION
        | FLAG_GRANT_WRITE_URI_PERMISSION
        | FLAG_GRANT_PERSISTABLE_URI_PERMISSION
        | FLAG_GRANT_PREFIX_URI_PERMISSION;
    let _ = env.call_method(
        &helper_intent,
        jni_str!("addFlags"),
        jni_sig!("(I)Landroid/content/Intent;"),
        &[JValue::Int(grant_flags)],
    )?;

    let key_request_code = JString::new(env, RLOBKIT_EXTRA_REQUEST_CODE)?;
    let _ = env.call_method(
        &helper_intent,
        jni_str!("putExtra"),
        jni_sig!("(Ljava/lang/String;I)Landroid/content/Intent;"),
        &[JValue::Object(&key_request_code), JValue::Int(request_code)],
    )?;

    Ok(helper_intent)
}

fn start_helper_activity_for_result(
    target_intent: Global<Intent<'static>>,
    request_code: i32,
) -> Result<(), RlobKitError> {
    log::info!("rlobkit-dialogs: launching helper activity request_code={request_code}");
    with_android_env(move |env| {
        let context =
            current_context(env).map_err(|e| annotate_jni_error(env, "current_context", e))?;

        let target_ref = env
            .new_local_ref(target_intent.as_obj())
            .map_err(|e| annotate_jni_error(env, "new_local_ref(target)", e))?;
        let target_intent = Intent::cast_local(env, target_ref)
            .map_err(|e| annotate_jni_error(env, "cast_local(target)", e))?;
        let helper_intent = build_helper_launch_intent(env, &context, &target_intent, request_code)
            .map_err(|e| annotate_jni_error(env, "build_helper_launch_intent", e))?;

        let _ = env
            .call_method(
                &helper_intent,
                jni_str!("addFlags"),
                jni_sig!("(I)Landroid/content/Intent;"),
                &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
            )
            .map_err(|e| annotate_jni_error(env, "Intent.addFlags", e))?;

        let _ = env
            .call_method(
                &context,
                jni_str!("startActivity"),
                jni_sig!("(Landroid/content/Intent;)V"),
                &[JValue::Object(&helper_intent)],
            )
            .map_err(|e| annotate_jni_error(env, "Context.startActivity", e))?;
        Ok(())
    })
}

fn resolve_display_name(uri_str: &str) -> Option<String> {
    with_android_env(|env| {
        let context = current_context(env)?;

        let resolver = env
            .call_method(
                &context,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;

        let juri_text = JString::new(env, uri_str)?;
        let juri_class: jni::objects::JClass<'_> = env.find_class(jni_str!("android/net/Uri"))?;
        let juri = env
            .call_static_method(
                juri_class,
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&juri_text.into())],
            )?
            .l()?;

        // Projection: new String[]{"_display_name"}
        let name_col = JString::new(env, "_display_name")?;
        let name_arr = JObjectArray::<JString>::new(env, 1, JString::null())?;
        name_arr.set_element(env, 0, name_col)?;

        let cursor = env
            .call_method(
                &resolver,
                jni_str!("query"),
                jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
                &[
                    JValue::Object(&juri),
                    JValue::Object(&name_arr),
                    JValue::Object(&JObject::null()),
                    JValue::Object(&JObject::null()),
                    JValue::Object(&JObject::null()),
                ],
            )?
            .l()?;

        if cursor.is_null() {
            return Ok(None);
        }

        let result = (|| -> Result<Option<String>, JniError> {
            if !env.call_method(&cursor, jni_str!("moveToFirst"), jni_sig!("()Z"), &[])?.z()? {
                return Ok(None);
            }

            let name_col2 = JString::new(env, "_display_name")?;
            let col_idx = env.call_method(&cursor, jni_str!("getColumnIndexOrThrow"), jni_sig!("(Ljava/lang/String;)I"), &[JValue::Object(&name_col2.into())])?.i()?;

            let name_obj = env.call_method(&cursor, jni_str!("getString"), jni_sig!("(I)Ljava/lang/String;"), &[JValue::Int(col_idx)])?.l()?;

            if name_obj.is_null() {
                return Ok(None);
            }

            let name = JString::cast_local(env, name_obj)?.try_to_string(env)?;
            Ok(Some(name))
        })();

        let _ = env.call_method(&cursor, jni_str!("close"), jni_sig!("()V"), &[]);
        result
    })
    .ok()
    .flatten()
}

fn resolve_size(uri_str: &str) -> Option<u64> {
    with_android_env(|env| {
        let context = current_context(env)?;

        let resolver = env
            .call_method(
                &context,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;

        let juri_text = JString::new(env, uri_str)?;
        let juri_class: jni::objects::JClass<'_> = env.find_class(jni_str!("android/net/Uri"))?;
        let juri = env
            .call_static_method(
                juri_class,
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&juri_text.into())],
            )?
            .l()?;

        let size_col = JString::new(env, "_size")?;
        let size_arr = JObjectArray::<JString>::new(env, 1, JString::null())?;
        size_arr.set_element(env, 0, size_col)?;

        let cursor = env
            .call_method(
                &resolver,
                jni_str!("query"),
                jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
                &[
                    JValue::Object(&juri),
                    JValue::Object(&size_arr),
                    JValue::Object(&JObject::null()),
                    JValue::Object(&JObject::null()),
                    JValue::Object(&JObject::null()),
                ],
            )?
            .l()?;

        if cursor.is_null() {
            return Ok(None);
        }

        let result = (|| -> Result<Option<u64>, JniError> {
            if !env.call_method(&cursor, jni_str!("moveToFirst"), jni_sig!("()Z"), &[])?.z()? {
                return Ok(None);
            }

            let size_col2 = JString::new(env, "_size")?;
            let col_idx = env.call_method(&cursor, jni_str!("getColumnIndexOrThrow"), jni_sig!("(Ljava/lang/String;)I"), &[JValue::Object(&size_col2.into())])?.i()?;

            let size_obj = env.call_method(&cursor, jni_str!("getString"), jni_sig!("(I)Ljava/lang/String;"), &[JValue::Int(col_idx)])?.l()?;

            if size_obj.is_null() {
                return Ok(None);
            }

            let size_str = JString::cast_local(env, size_obj)?.try_to_string(env)?;
            Ok(size_str.parse::<u64>().ok())
        })();

        let _ = env.call_method(&cursor, jni_str!("close"), jni_sig!("()V"), &[]);
        result
    })
    .ok()
    .flatten()
}

fn resolve_mime_type(uri_str: &str) -> Option<String> {
    with_android_env(|env| {
        let context = current_context(env)?;
        let resolver = env
            .call_method(
                &context,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;

        let juri_text = JString::new(env, uri_str)?;
        let juri_class: jni::objects::JClass<'_> = env.find_class(jni_str!("android/net/Uri"))?;
        let juri = env
            .call_static_method(
                juri_class,
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&juri_text.into())],
            )?
            .l()?;

        let mime_obj = env
            .call_method(
                &resolver,
                jni_str!("getType"),
                jni_sig!("(Landroid/net/Uri;)Ljava/lang/String;"),
                &[JValue::Object(&juri)],
            )?
            .l()?;

        if mime_obj.is_null() {
            return Ok(None);
        }

        let mime = JString::cast_local(env, mime_obj)?.try_to_string(env)?;
        Ok(Some(mime))
    })
    .ok()
    .flatten()
}

fn to_uri_string(env: &mut Env<'_>, uri: &Uri<'_>) -> Result<Option<String>, JniError> {
    if uri.is_null() {
        return Ok(None);
    }
    let text = uri.to_java_string(env)?;
    text.try_to_string(env).map(Some)
}

fn take_persistable_uri_permission(uri: &str, grant_flags: i32) -> Result<(), RlobKitError> {
    with_android_env(|env| {
        if (grant_flags & FLAG_GRANT_PERSISTABLE_URI_PERMISSION) == 0 {
            log::info!(
                "rlobkit-dialogs: skip persist URI permission for {} (flags=0x{:x})",
                uri,
                grant_flags
            );
            return Ok(());
        }

        let context = current_context(env)?;
        let resolver = env
            .call_method(
                &context,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;
        let resolver = ContentResolver::cast_local(env, resolver)?;

        let uri_text = uri.to_string();
        let uri = JString::new(env, uri)?;
        let uri = Uri::parse(env, uri)?;

        let mut flags =
            grant_flags & (FLAG_GRANT_READ_URI_PERMISSION | FLAG_GRANT_WRITE_URI_PERMISSION);
        if flags == 0 {
            flags = FLAG_GRANT_READ_URI_PERMISSION;
        }

        log::info!(
            "rlobkit-dialogs: takePersistableUriPermission uri={} flags=0x{:x} rw=0x{:x}",
            uri_text,
            grant_flags,
            flags
        );
        resolver.take_persistable_uri_permission(env, uri, flags)
    })
}

fn prepare_open_document_intent(
    opts: &OpenFileOptions,
    allow_multiple: bool,
) -> Result<Global<Intent<'static>>, RlobKitError> {
    with_android_env(|env| {
        let action = JString::new(env, ACTION_OPEN_DOCUMENT)?;
        let mut intent = Intent::new(env, action)?;

        let openable = JString::new(env, CATEGORY_OPENABLE)?;
        intent = intent.add_category(env, openable)?;

        let mime = opts.file_type.mime_types();
        let mime = if mime.is_empty() {
            "*/*"
        } else if mime.len() == 1 {
            mime[0]
        } else {
            "*/*"
        };

        let mime = JString::new(env, mime)?;
        intent = intent.set_type(env, mime)?;
        put_mime_filters(env, &intent, &opts.file_type.mime_types())?;

        let request_flags = FLAG_GRANT_READ_URI_PERMISSION
            | FLAG_GRANT_PERSISTABLE_URI_PERMISSION
            | FLAG_GRANT_PREFIX_URI_PERMISSION;
        let _ = env.call_method(
            &intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(request_flags)],
        )?;

        if allow_multiple {
            let key = JString::new(env, EXTRA_ALLOW_MULTIPLE)?;
            let _ = intent.put_extra_bool(env, key, true)?;
        }

        if let Some(title) = &opts.title {
            let key = JString::new(env, EXTRA_TITLE)?;
            let value = JString::new(env, title.as_str())?;
            let _ = intent.put_extra_string(env, key, value)?;
        }

        env.new_cast_global_ref::<Intent>(&intent)
    })
}

fn prepare_open_directory_intent(
    opts: &OpenDirectoryOptions,
) -> Result<Global<Intent<'static>>, RlobKitError> {
    with_android_env(|env| {
        let action = JString::new(env, ACTION_OPEN_DOCUMENT_TREE)?;
        let intent = Intent::new(env, action)?;

        let request_flags = FLAG_GRANT_READ_URI_PERMISSION
            | FLAG_GRANT_WRITE_URI_PERMISSION
            | FLAG_GRANT_PERSISTABLE_URI_PERMISSION
            | FLAG_GRANT_PREFIX_URI_PERMISSION;
        let _ = env.call_method(
            &intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(request_flags)],
        )?;

        if let Some(title) = &opts.title {
            let key = JString::new(env, EXTRA_TITLE)?;
            let value = JString::new(env, title.as_str())?;
            let _ = intent.put_extra_string(env, key, value)?;
        }

        env.new_cast_global_ref::<Intent>(&intent)
    })
}

fn prepare_create_document_intent(
    opts: &SaveFileOptions,
) -> Result<Global<Intent<'static>>, RlobKitError> {
    with_android_env(|env| {
        let action = JString::new(env, ACTION_CREATE_DOCUMENT)?;
        let mut intent = Intent::new(env, action)?;

        let openable = JString::new(env, CATEGORY_OPENABLE)?;
        intent = intent.add_category(env, openable)?;

        let mime = JString::new(env, mime_from_extension(opts.extension.as_deref()))?;
        intent = intent.set_type(env, mime)?;

        let request_flags = FLAG_GRANT_READ_URI_PERMISSION
            | FLAG_GRANT_WRITE_URI_PERMISSION
            | FLAG_GRANT_PERSISTABLE_URI_PERMISSION
            | FLAG_GRANT_PREFIX_URI_PERMISSION;
        let _ = env.call_method(
            &intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(request_flags)],
        )?;

        let suggested_name = match (&opts.suggested_name, &opts.extension) {
            (Some(name), Some(ext)) if !name.ends_with(ext.trim_start_matches('.')) => {
                format!("{}.{}", name, ext.trim_start_matches('.'))
            }
            (Some(name), _) => name.clone(),
            (None, Some(ext)) => format!("untitled.{}", ext.trim_start_matches('.')),
            (None, None) => "untitled".to_string(),
        };

        let key = JString::new(env, EXTRA_TITLE)?;
        let value = JString::new(env, suggested_name.as_str())?;
        let _ = intent.put_extra_string(env, key, value)?;

        env.new_cast_global_ref::<Intent>(&intent)
    })
}

fn launch_and_wait(
    intent: Global<Intent<'static>>,
    request_code: i32,
) -> Result<ActivityResult, RlobKitError> {
    if !helper_activity_available() {
        log::warn!("rlobkit-dialogs: helper activity precheck failed; attempting launch anyway");
    }

    begin_request(request_code)?;
    let launch_result = start_helper_activity_for_result(intent, request_code);

    if let Err(error) = launch_result {
        cancel_request();
        return Err(error);
    }
    wait_for_result(request_code)
}

pub fn read_file_to_path(source: &PlatformFile, dest_path: &Path) -> Result<(), RlobKitError> {
    let uri = source.uri().ok_or_else(|| {
        RlobKitError::UnsupportedOperation("Android source is not a content URI".into())
    })?;

    let fd = with_android_env(|env| open_readable_fd_for_uri(env, uri))?;

    if fd < 0 {
        return Err(RlobKitError::UnsupportedOperation(format!(
            "Failed to obtain readable file descriptor (fd={})",
            fd
        )));
    }

    let mut source_file = unsafe { std::fs::File::from_raw_fd(fd) };
    let mut dest_file = std::fs::File::create(dest_path)?;
    std::io::copy(&mut source_file, &mut dest_file).map_err(RlobKitError::from)?;

    Ok(())
}

fn open_readable_fd_for_uri(env: &mut Env<'_>, uri: &str) -> Result<i32, JniError> {
    let context = current_context(env).map_err(|e| annotate_jni_error(env, "read.context", e))?;

    let resolver = env
        .call_method(
            &context,
            jni_str!("getContentResolver"),
            jni_sig!("()Landroid/content/ContentResolver;"),
            &[],
        )
        .map_err(|e| annotate_jni_error(env, "read.getContentResolver", e))?
        .l()
        .map_err(|e| annotate_jni_error(env, "read.getContentResolver.as_l", e))?;

    let juri_class: jni::objects::JClass<'_> = env
        .find_class(jni_str!("android/net/Uri"))
        .map_err(|e| annotate_jni_error(env, "read.findClass(Uri)", e))?;
    let juri_text =
        JString::new(env, uri).map_err(|e| annotate_jni_error(env, "read.newString(uri)", e))?;
    let juri = env
        .call_static_method(
            juri_class,
            jni_str!("parse"),
            jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
            &[JValue::Object(&juri_text.into())],
        )
        .map_err(|e| annotate_jni_error(env, "read.Uri.parse", e))?
        .l()
        .map_err(|e| annotate_jni_error(env, "read.Uri.parse.as_l", e))?;

    best_effort_grant_self_uri_permission(
        env,
        &context,
        &juri,
        FLAG_GRANT_READ_URI_PERMISSION,
        uri,
    );
    best_effort_take_persistable_uri_permission(
        env,
        &resolver,
        &juri,
        FLAG_GRANT_READ_URI_PERMISSION,
        uri,
    );

    let mode =
        JString::new(env, "r").map_err(|e| annotate_jni_error(env, "read.newString(mode)", e))?;
    let mode_obj: JObject<'_> = mode.into();

    let pfd = match env.call_method(
        &resolver,
        jni_str!("openFileDescriptor"),
        jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"),
        &[JValue::Object(&juri), JValue::Object(&mode_obj)],
    ) {
        Ok(value) => value
            .l()
            .map_err(|e| annotate_jni_error(env, "read.openFileDescriptor.as_l", e))?,
        Err(JniError::JavaException) => {
            let _ = env.exception_catch();
            return Err(JniError::MethodNotFound {
                name: "openFileDescriptor".into(),
                sig: "Java exception".into(),
            });
        }
        Err(other) => return Err(annotate_jni_error(env, "read.openFileDescriptor", other)),
    };

    if pfd.is_null() {
        return Err(JniError::MethodNotFound {
            name: "openFileDescriptor".into(),
            sig: "returned null".into(),
        });
    }

    let fd = env
        .call_method(&pfd, jni_str!("detachFd"), jni_sig!("()I"), &[])
        .map_err(|e| annotate_jni_error(env, "read.detachFd", e))?
        .i()
        .map_err(|e| annotate_jni_error(env, "read.detachFd.as_i", e))?;

    env.delete_local_ref(pfd);
    Ok(fd)
}

fn android_read_bytes(uri: &str) -> Result<Bytes, RlobKitError> {
    let fd = with_android_env(|env| open_readable_fd_for_uri(env, uri))?;
    if fd < 0 {
        return Err(RlobKitError::UnsupportedOperation(format!(
            "Failed to obtain readable file descriptor (fd={})",
            fd
        )));
    }
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).map_err(RlobKitError::from)?;
    Ok(Bytes::from(buf))
}

pub fn write_file_from_path(target: &PlatformFile, source_path: &Path) -> Result<(), RlobKitError> {
    let uri = target.uri().ok_or_else(|| {
        RlobKitError::UnsupportedOperation("Android target is not a content URI".into())
    })?;

    if let Some(fd) = take_writable_fd_for_uri(uri) {
        let mut source = std::fs::File::open(source_path)?;
        let mut sink = unsafe { std::fs::File::from_raw_fd(fd) };
        std::io::copy(&mut source, &mut sink)?;
        sink.flush()?;
        return Ok(());
    }

    with_android_env(|env| {
        let out_stream = open_output_stream_for_uri(env, uri)?;
        let mut file = std::fs::File::open(source_path).map_err(|e| JniError::MethodNotFound {
            name: "File.open".into(),
            sig: format!("{}: {e}", source_path.display()),
        })?;
        let mut buf = [0u8; 64 * 1024];
        let copied = (|| -> Result<(), JniError> {
            loop {
                let n = file.read(&mut buf).map_err(|e| JniError::MethodNotFound {
                    name: "File.read".into(),
                    sig: e.to_string(),
                })?;
                if n == 0 {
                    break;
                }
                write_bytes_to_output_stream(env, &out_stream, &buf[..n])?;
            }
            Ok(())
        })();
        let closed = flush_and_close_output_stream(env, &out_stream);
        copied.and(closed)
    })
}

fn open_output_stream_for_uri<'a>(env: &mut Env<'a>, uri: &str) -> Result<JObject<'a>, JniError> {
    let context = current_context(env).map_err(|e| annotate_jni_error(env, "write.context", e))?;
    let resolver = env
        .call_method(
            &context,
            jni_str!("getContentResolver"),
            jni_sig!("()Landroid/content/ContentResolver;"),
            &[],
        )
        .map_err(|e| annotate_jni_error(env, "write.getContentResolver", e))?
        .l()
        .map_err(|e| annotate_jni_error(env, "write.getContentResolver.as_l", e))?;

    let juri_class: jni::objects::JClass<'_> = env
        .find_class(jni_str!("android/net/Uri"))
        .map_err(|e| annotate_jni_error(env, "write.findClass(Uri)", e))?;
    let juri_text =
        JString::new(env, uri).map_err(|e| annotate_jni_error(env, "write.newString(uri)", e))?;
    let juri = env
        .call_static_method(
            juri_class,
            jni_str!("parse"),
            jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
            &[JValue::Object(&juri_text.into())],
        )
        .map_err(|e| annotate_jni_error(env, "write.Uri.parse", e))?
        .l()
        .map_err(|e| annotate_jni_error(env, "write.Uri.parse.as_l", e))?;

    best_effort_grant_self_uri_permission(
        env,
        &context,
        &juri,
        FLAG_GRANT_READ_URI_PERMISSION | FLAG_GRANT_WRITE_URI_PERMISSION,
        uri,
    );
    best_effort_take_persistable_uri_permission(
        env,
        &resolver,
        &juri,
        FLAG_GRANT_READ_URI_PERMISSION | FLAG_GRANT_WRITE_URI_PERMISSION,
        uri,
    );

    let mode =
        JString::new(env, "wt").map_err(|e| annotate_jni_error(env, "write.newString(mode)", e))?;
    let mode_obj: JObject<'_> = mode.into();

    let out_stream = match env.call_method(
        &resolver,
        jni_str!("openOutputStream"),
        jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Ljava/io/OutputStream;"),
        &[JValue::Object(&juri), JValue::Object(&mode_obj)],
    ) {
        Ok(value) => value
            .l()
            .map_err(|e| annotate_jni_error(env, "write.openOutputStream(wt).as_l", e))?,
        Err(JniError::JavaException) => {
            let _ = env.exception_catch();
            env.call_method(
                &resolver,
                jni_str!("openOutputStream"),
                jni_sig!("(Landroid/net/Uri;)Ljava/io/OutputStream;"),
                &[JValue::Object(&juri)],
            )
            .map_err(|e| annotate_jni_error(env, "write.openOutputStream(default)", e))?
            .l()
            .map_err(|e| annotate_jni_error(env, "write.openOutputStream(default).as_l", e))?
        }
        Err(other) => {
            return Err(annotate_jni_error(env, "write.openOutputStream(wt)", other));
        }
    };

    if out_stream.is_null() {
        return Err(JniError::MethodNotFound {
            name: "openOutputStream".into(),
            sig: "returned null".into(),
        });
    }

    Ok(out_stream)
}

fn write_bytes_to_output_stream(
    env: &mut Env<'_>,
    out_stream: &JObject<'_>,
    data: &[u8],
) -> Result<(), JniError> {
    let mut offset = 0;
    while offset < data.len() {
        let chunk_len = (data.len() - offset).min(64 * 1024);
        let chunk = &data[offset..offset + chunk_len];
        let jarr: JByteArray<'_> = env
            .new_byte_array(chunk_len)
            .map_err(|e| annotate_jni_error(env, "write.new_byte_array", e))?;
        let tmp_i8: &[i8] =
            unsafe { std::slice::from_raw_parts(chunk.as_ptr() as *const i8, chunk_len) };
        jarr.set_region(env, 0, tmp_i8)
            .map_err(|e| annotate_jni_error(env, "write.set_byte_array_region", e))?;
        let jarr_obj: JObject<'_> = jarr.into();
        env.call_method(
            out_stream,
            jni_str!("write"),
            jni_sig!("([B)V"),
            &[JValue::Object(&jarr_obj)],
        )
        .map_err(|e| annotate_jni_error(env, "write.OutputStream.write", e))?;
        env.delete_local_ref(jarr_obj);
        offset += chunk_len;
    }
    Ok(())
}

fn flush_and_close_output_stream(
    env: &mut Env<'_>,
    out_stream: &JObject<'_>,
) -> Result<(), JniError> {
    env.call_method(out_stream, jni_str!("flush"), jni_sig!("()V"), &[])
        .map_err(|e| annotate_jni_error(env, "write.OutputStream.flush", e))?;
    env.call_method(out_stream, jni_str!("close"), jni_sig!("()V"), &[])
        .map_err(|e| annotate_jni_error(env, "write.OutputStream.close", e))?;
    Ok(())
}

fn android_write_bytes(uri: &str, data: &[u8]) -> Result<(), RlobKitError> {
    if let Some(fd) = take_writable_fd_for_uri(uri) {
        let mut sink = unsafe { std::fs::File::from_raw_fd(fd) };
        sink.write_all(data)?;
        sink.flush()?;
        return Ok(());
    }
    with_android_env(|env| {
        let out_stream = open_output_stream_for_uri(env, uri)?;
        let written = write_bytes_to_output_stream(env, &out_stream, data);
        let closed = flush_and_close_output_stream(env, &out_stream);
        written.and(closed)
    })
}

fn uris_from_result(result: ActivityResult, allow_multiple: bool) -> Vec<String> {
    if allow_multiple {
        if result.clip_uris.is_empty() {
            result.data_uri.into_iter().collect()
        } else {
            result.clip_uris
        }
    } else {
        result
            .data_uri
            .into_iter()
            .chain(result.clip_uris.into_iter().take(1))
            .take(1)
            .collect()
    }
}

fn content_resolver<'a>(env: &mut Env<'a>) -> Result<JObject<'a>, JniError> {
    let context = current_context(env)?;
    let resolver = env
        .call_method(
            &context,
            jni_str!("getContentResolver"),
            jni_sig!("()Landroid/content/ContentResolver;"),
            &[],
        )?
        .l()?;
    Ok(resolver)
}

/// The host app's display name, used for the capture album and file prefix so
/// the shared library does not bake one app's identity in. Falls back to
/// generic names when the label cannot be read.
fn host_capture_names(env: &mut Env<'_>) -> (String, String) {
    let label = (|| -> Result<String, JniError> {
        let context = current_context(env)?;
        let package_manager = env
            .call_method(
                &context,
                jni_str!("getPackageManager"),
                jni_sig!("()Landroid/content/pm/PackageManager;"),
                &[],
            )?
            .l()?;
        let package_name = env
            .call_method(
                &context,
                jni_str!("getPackageName"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let info = env
            .call_method(
                &package_manager,
                jni_str!("getApplicationInfo"),
                jni_sig!("(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;"),
                &[JValue::Object(&package_name), JValue::Int(0)],
            )?
            .l()?;
        let label = env
            .call_method(
                &package_manager,
                jni_str!("getApplicationLabel"),
                jni_sig!("(Landroid/content/pm/ApplicationInfo;)Ljava/lang/CharSequence;"),
                &[JValue::Object(&info)],
            )?
            .l()?;
        let text = env
            .call_method(
                &label,
                jni_str!("toString"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let text = JString::cast_local(env, text)?;
        Ok(text.mutf8_chars(env)?.to_string())
    })()
    .unwrap_or_default();
    let clean: String = label
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return ("DCIM/RlobKit".to_owned(), "rlobkit-capture".to_owned());
    }
    let prefix = clean.to_lowercase().replace(' ', "-");
    (format!("DCIM/{clean}"), format!("{prefix}-capture"))
}

fn capture_values<'a>(
    env: &mut Env<'a>,
    display_name: Option<&str>,
    pending: bool,
    album: &str,
    mime_type: &str,
) -> Result<JObject<'a>, JniError> {
    let values_class = env.find_class(jni_str!("android/content/ContentValues"))?;
    let values = env.new_object(values_class, jni_sig!("()V"), &[])?;
    let sdk = env
        .get_static_field(
            jni_str!("android/os/Build$VERSION"),
            jni_str!("SDK_INT"),
            jni_sig!("I"),
        )?
        .i()?;
    if let Some(name) = display_name {
        let mut entries = vec![("_display_name", name), ("mime_type", mime_type)];
        if sdk >= 29 {
            entries.push(("relative_path", album));
        }
        for (key, value) in entries {
            let jkey = JString::new(env, key)?;
            let jvalue = JString::new(env, value)?;
            env.call_method(
                &values,
                jni_str!("put"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
                &[JValue::Object(&jkey.into()), JValue::Object(&jvalue.into())],
            )?;
        }
    }
    let int_class = env.find_class(jni_str!("java/lang/Integer"))?;
    let pending_value = env
        .call_static_method(
            int_class,
            jni_str!("valueOf"),
            jni_sig!("(I)Ljava/lang/Integer;"),
            &[JValue::Int(if pending { 1 } else { 0 })],
        )?
        .l()?;
    if sdk >= 29 {
        let pending_key = JString::new(env, "is_pending")?;
        env.call_method(
            &values,
            jni_str!("put"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/Integer;)V"),
            &[
                JValue::Object(&pending_key.into()),
                JValue::Object(&pending_value),
            ],
        )?;
    }
    Ok(values)
}

fn create_pending_capture_image(
    env: &mut Env<'_>,
    options: &crate::picker::CaptureOptions,
) -> Result<(String, String), JniError> {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let (host_album, host_prefix) = host_capture_names(env);
    let prefix = if options.name_prefix.is_empty() {
        host_prefix.as_str()
    } else {
        options.name_prefix.as_str()
    };
    let display_name = format!("{prefix}-{millis}.jpg");
    let album = if options.album.is_empty() {
        host_album.as_str()
    } else {
        options.album.as_str()
    };
    let resolver = content_resolver(env)?;
    let values = capture_values(
        env,
        Some(&display_name),
        true,
        album,
        options.mime_type.as_str(),
    )?;
    let media_class = env.find_class(jni_str!("android/provider/MediaStore$Images$Media"))?;
    let collection = env
        .get_static_field(
            &media_class,
            jni_str!("EXTERNAL_CONTENT_URI"),
            jni_sig!("Landroid/net/Uri;"),
        )?
        .l()?;
    let uri = env
        .call_method(
            &resolver,
            jni_str!("insert"),
            jni_sig!("(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;"),
            &[JValue::Object(&collection), JValue::Object(&values)],
        )?
        .l()?;
    let text_obj = env
        .call_method(
            &uri,
            jni_str!("toString"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    let text = JString::cast_local(env, text_obj)?;
    let uri_string = text.try_to_string(env)?;
    Ok((uri_string, display_name))
}

fn parse_uri<'a>(env: &mut Env<'a>, uri: &str) -> Result<Uri<'a>, JniError> {
    let text = JString::new(env, uri)?;
    Uri::parse(env, text)
}

fn set_capture_pending(env: &mut Env<'_>, uri: &str, pending: bool) -> Result<(), JniError> {
    let resolver = content_resolver(env)?;
    let values = capture_values(env, None, pending, "DCIM/RlobKit", "image/jpeg")?;
    let juri = parse_uri(env, uri)?;
    env.call_method(
        &resolver,
        jni_str!("update"),
        jni_sig!(
            "(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I"
        ),
        &[
            JValue::Object(&juri),
            JValue::Object(&values),
            JValue::Object(&JObject::null()),
            JValue::Object(&JObject::null()),
        ],
    )?;
    Ok(())
}

fn delete_capture_image(env: &mut Env<'_>, uri: &str) -> Result<(), JniError> {
    let resolver = content_resolver(env)?;
    let juri = parse_uri(env, uri)?;
    env.call_method(
        &resolver,
        jni_str!("delete"),
        jni_sig!("(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I"),
        &[
            JValue::Object(&juri),
            JValue::Object(&JObject::null()),
            JValue::Object(&JObject::null()),
        ],
    )?;
    Ok(())
}

fn has_camera_permission() -> Result<bool, RlobKitError> {
    with_android_env(|env| {
        let context = current_context(env)?;
        let permission = JString::new(env, "android.permission.CAMERA")?;
        let granted = env
            .call_method(
                &context,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission)],
            )?
            .i()?;
        Ok(granted == 0)
    })
}

pub fn is_device_secure() -> bool {
    with_android_env(|env| {
        let context = current_context(env)?;
        let service = JString::new(env, "keyguard")?;
        let manager = env
            .call_method(
                &context,
                jni_str!("getSystemService"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[JValue::Object(&service.into())],
            )?
            .l()?;
        if manager.is_null() {
            return Ok(false);
        }
        let secure = env
            .call_method(&manager, jni_str!("isDeviceSecure"), jni_sig!("()Z"), &[])?
            .z()?;
        Ok(secure)
    })
    .unwrap_or(false)
}

pub fn request_device_credential_blocking(
    title: &str,
    subtitle: &str,
) -> Result<bool, RlobKitError> {
    let code = next_request_code(SLOT_DEVICE_CREDENTIAL);
    begin_request(code)?;
    let launch_result = with_android_env(|env| {
        let context = current_context(env)?;
        let dummy_action = JString::new(env, "")?;
        let dummy_target = Intent::new(env, dummy_action)?;
        let helper_intent =
            build_helper_launch_intent(env, &context, &dummy_target, code)?;
        let key = JString::new(env, EXTRA_REQUEST_DEVICE_CREDENTIAL)?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Z)Landroid/content/Intent;"),
            &[JValue::Object(&key), JValue::Bool(true as _)],
        )?;
        let key_title = JString::new(env, EXTRA_CREDENTIAL_TITLE)?;
        let title_value = JString::new(env, title)?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
            &[
                JValue::Object(&key_title.into()),
                JValue::Object(&title_value.into()),
            ],
        )?;
        let key_subtitle = JString::new(env, EXTRA_CREDENTIAL_SUBTITLE)?;
        let subtitle_value = JString::new(env, subtitle)?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
            &[
                JValue::Object(&key_subtitle.into()),
                JValue::Object(&subtitle_value.into()),
            ],
        )?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
        )?;
        env.call_method(
            &context,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&helper_intent)],
        )?;
        Ok(())
    });
    if let Err(error) = launch_result {
        cancel_request();
        return Err(error);
    }
    let result = wait_for_result(code)?;
    Ok(result.result_code == RESULT_OK)
}

pub fn has_record_audio_permission() -> bool {
    with_android_env(|env| {
        let context = current_context(env)?;
        let permission = JString::new(env, "android.permission.RECORD_AUDIO")?;
        let granted = env
            .call_method(
                &context,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission)],
            )?
            .i()?;
        Ok(granted == 0)
    })
    .unwrap_or(false)
}

pub fn request_record_audio_permission_blocking() -> Result<bool, RlobKitError> {
    if has_record_audio_permission() {
        return Ok(true);
    }
    let code = next_request_code(SLOT_RECORD_AUDIO_PERMISSION);
    begin_request(code)?;
    let launch_result = with_android_env(|env| {
        let context = current_context(env)?;
        let dummy_action = JString::new(env, "")?;
        let dummy_target = Intent::new(env, dummy_action)?;
        let helper_intent = build_helper_launch_intent(
            env,
            &context,
            &dummy_target,
            code,
        )?;
        let key = JString::new(env, EXTRA_REQUEST_PERMISSION)?;
        let permission = JString::new(env, "android.permission.RECORD_AUDIO")?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
            &[
                JValue::Object(&key.into()),
                JValue::Object(&permission.into()),
            ],
        )?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
        )?;
        env.call_method(
            &context,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&helper_intent)],
        )?;
        Ok(())
    });
    if let Err(error) = launch_result {
        cancel_request();
        return Err(error);
    }
    let result = wait_for_result(code)?;
    Ok(result.result_code == RESULT_OK && has_record_audio_permission())
}

pub fn request_notification_permission_blocking() -> Result<bool, RlobKitError> {
    let code = next_request_code(SLOT_NOTIFICATION_PERMISSION);
    begin_request(code)?;
    let launch_result = with_android_env(|env| {
        let context = current_context(env)?;
        let dummy_action = JString::new(env, "")?;
        let dummy_target = Intent::new(env, dummy_action)?;
        let helper_intent = build_helper_launch_intent(
            env,
            &context,
            &dummy_target,
            code,
        )?;
        let key = JString::new(env, EXTRA_REQUEST_PERMISSION)?;
        let permission = JString::new(env, "android.permission.POST_NOTIFICATIONS")?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
            &[
                JValue::Object(&key.into()),
                JValue::Object(&permission.into()),
            ],
        )?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
        )?;
        env.call_method(
            &context,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&helper_intent)],
        )?;
        Ok(())
    });
    if let Err(error) = launch_result {
        cancel_request();
        return Err(error);
    }
    let result = wait_for_result(code)?;
    Ok(result.result_code == RESULT_OK)
}

pub fn has_local_network_permission() -> bool {
    with_android_env(|env| {
        let sdk = env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )?
            .i()?;
        if sdk < 37 {
            return Ok(true);
        }
        let context = current_context(env)?;
        let permission = JString::new(env, "android.permission.ACCESS_LOCAL_NETWORK")?;
        let granted = env
            .call_method(
                &context,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission)],
            )?
            .i()?;
        Ok(granted == 0)
    })
    .unwrap_or(true)
}

pub fn request_local_network_permission_blocking() -> Result<bool, RlobKitError> {
    if has_local_network_permission() {
        return Ok(true);
    }
    let code = next_request_code(SLOT_LOCAL_NETWORK_PERMISSION);
    begin_request(code)?;
    let launch_result = with_android_env(|env| {
        let context = current_context(env)?;
        let dummy_action = JString::new(env, "")?;
        let dummy_target = Intent::new(env, dummy_action)?;
        let helper_intent = build_helper_launch_intent(
            env,
            &context,
            &dummy_target,
            code,
        )?;
        let key = JString::new(env, EXTRA_REQUEST_PERMISSION)?;
        let permission = JString::new(env, "android.permission.ACCESS_LOCAL_NETWORK")?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
            &[
                JValue::Object(&key.into()),
                JValue::Object(&permission.into()),
            ],
        )?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
        )?;
        env.call_method(
            &context,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&helper_intent)],
        )?;
        Ok(())
    });
    if let Err(error) = launch_result {
        cancel_request();
        return Err(error);
    }
    let result = wait_for_result(code)?;
    Ok(result.result_code == RESULT_OK && has_local_network_permission())
}

fn request_camera_permission() -> Result<bool, RlobKitError> {
    let code = next_request_code(SLOT_CAMERA_PERMISSION);
    begin_request(code)?;
    let launch_result = with_android_env(|env| {
        let context = current_context(env)?;
        let dummy_action = JString::new(env, "")?;
        let dummy_target = Intent::new(env, dummy_action)?;
        let helper_intent =
            build_helper_launch_intent(env, &context, &dummy_target, code)?;
        let key = JString::new(env, EXTRA_REQUEST_CAMERA_PERMISSION)?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Z)Landroid/content/Intent;"),
            &[JValue::Object(&key), JValue::Bool(true as _)],
        )?;
        let _ = env.call_method(
            &helper_intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
        )?;
        env.call_method(
            &context,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&helper_intent)],
        )?;
        Ok(())
    });
    if let Err(error) = launch_result {
        cancel_request();
        return Err(error);
    }
    let result = wait_for_result(code)?;
    Ok(result.result_code == RESULT_OK)
}

pub async fn capture_photo() -> Result<Option<PlatformFile>, RlobKitError> {
    capture_photo_with(crate::picker::CaptureOptions::default()).await
}

pub async fn capture_photo_with(
    options: crate::picker::CaptureOptions,
) -> Result<Option<PlatformFile>, RlobKitError> {
    if !has_camera_permission()? && !request_camera_permission()? {
        // A denied permission is not the same as backing out of the camera.
        return Err(RlobKitError::PermissionDenied("camera".into()));
    }
    let (uri_string, display_name) =
        with_android_env(|env| create_pending_capture_image(env, &options))?;
    let intent = with_android_env(|env| {
        let action = JString::new(env, ACTION_IMAGE_CAPTURE)?;
        let intent = Intent::new(env, action)?;
        let uri = parse_uri(env, &uri_string)?;
        let key = JString::new(env, EXTRA_OUTPUT)?;
        let intent = env
            .call_method(
                &intent,
                jni_str!("putExtra"),
                jni_sig!("(Ljava/lang/String;Landroid/os/Parcelable;)Landroid/content/Intent;"),
                &[JValue::Object(&key.into()), JValue::Object(&uri)],
            )?
            .l()?;
        let intent = Intent::cast_local(env, intent)?;
        let _ = env.call_method(
            &intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(FLAG_GRANT_WRITE_URI_PERMISSION)],
        )?;
        env.new_cast_global_ref::<Intent>(&intent)
    })?;
    let result = match launch_and_wait(intent, next_request_code(SLOT_CAPTURE_PHOTO)) {
        Ok(result) => result,
        Err(error) => {
            let _ = with_android_env(|env| delete_capture_image(env, &uri_string));
            return Err(error);
        }
    };
    if result.result_code != RESULT_OK {
        let _ = with_android_env(|env| delete_capture_image(env, &uri_string));
        return Ok(None);
    }
    with_android_env(|env| set_capture_pending(env, &uri_string, false))?;
    let size = resolve_size(&uri_string);
    Ok(Some(PlatformFile::from_uri(
        display_name,
        uri_string,
        size,
        Some("image/jpeg".to_string()),
    )))
}

pub async fn open_file_picker(
    opts: OpenFileOptions,
) -> Result<Option<Vec<PlatformFile>>, RlobKitError> {
    let allow_multiple = matches!(opts.mode, RlobKitMode::Multiple { .. });
    let request_code = next_request_code(if allow_multiple {
        SLOT_OPEN_MULTI
    } else {
        SLOT_OPEN_SINGLE
    });

    let intent = prepare_open_document_intent(&opts, allow_multiple)?;
    let result = launch_and_wait(intent, request_code)?;
    if result.result_code != RESULT_OK {
        return Ok(None);
    }

    let grant_flags = result.grant_flags;
    let mut uris = uris_from_result(result, allow_multiple);
    if let RlobKitMode::Multiple { limit: Some(limit) } = opts.mode {
        uris.truncate(limit.get());
    }

    if uris.is_empty() {
        return Ok(None);
    }

    let mut files = Vec::with_capacity(uris.len());
    for uri in uris {
        if let Err(err) = take_persistable_uri_permission(&uri, grant_flags) {
            log::warn!(
                "rlobkit-dialogs: failed to persist URI permission for {}: {}",
                uri,
                err
            );
        }
        let display_name =
            resolve_display_name(&uri).or_else(|| uri.rsplit('/').next().map(|s| s.to_string()));
        let name = display_name.unwrap_or_else(|| "file".to_string());
        let size = resolve_size(&uri);
        let mime_type = resolve_mime_type(&uri);
        files.push(PlatformFile::from_uri(name, uri, size, mime_type));
    }

    Ok(Some(files))
}

fn resolve_saf_tree_to_path(uri_str: &str) -> Option<PathBuf> {
    if !uri_str.starts_with("content://") {
        return Some(PathBuf::from(uri_str));
    }
    let tree_id = uri_str.split("/tree/").nth(1)?.split('?').next()?;
    let decoded = percent_decode(tree_id)?;
    if let Some(rest) = decoded.strip_prefix("primary:") {
        let external = with_android_env(|env| -> Result<String, JniError> {
            let cls = env.find_class(jni_str!("android/os/Environment"))?;
            let path_obj = env
                .call_static_method(
                    cls,
                    jni_str!("getExternalStorageDirectory"),
                    jni_sig!("()Ljava/io/File;"),
                    &[],
                )?
                .l()?;
            let jpath = env
                .call_method(
                    &path_obj,
                    jni_str!("getAbsolutePath"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            let jstr = JString::cast_local(env, jpath)?;
            Ok(jstr.mutf8_chars(env)?.to_string())
        })
        .ok()?;
        let path = PathBuf::from(external).join(rest);
        // Scoped storage can deny the raw path; keep the URI then.
        return std::fs::metadata(&path)
            .map(|meta| meta.is_dir())
            .unwrap_or(false)
            .then_some(path);
    }
    None
}

fn percent_decode(s: &str) -> Option<String> {
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hi = (bytes.next()? as char).to_digit(16)?;
            let lo = (bytes.next()? as char).to_digit(16)?;
            out.push((hi * 16 + lo) as u8);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

pub async fn open_directory_picker(
    opts: OpenDirectoryOptions,
) -> Result<Option<PlatformDirectory>, RlobKitError> {
    let intent = prepare_open_directory_intent(&opts)?;
    let result = launch_and_wait(intent, next_request_code(SLOT_OPEN_DIRECTORY))?;
    if result.result_code != RESULT_OK {
        return Ok(None);
    }

    let uri = result
        .data_uri
        .or_else(|| result.clip_uris.into_iter().next())
        .ok_or_else(|| RlobKitError::InvalidUri("No directory URI returned".into()))?;

    if let Err(err) = take_persistable_uri_permission(&uri, result.grant_flags) {
        log::warn!(
            "rlobkit-dialogs: failed to persist directory URI permission for {}: {}",
            uri,
            err
        );
    }

    let dir = if let Some(path) = resolve_saf_tree_to_path(&uri) {
        PlatformDirectory::new(path)
    } else {
        PlatformDirectory::from_uri(&uri)
    };
    Ok(Some(dir))
}

pub async fn open_file_saver(opts: SaveFileOptions) -> Result<Option<PlatformFile>, RlobKitError> {
    let intent = prepare_create_document_intent(&opts)?;
    let result = launch_and_wait(intent, next_request_code(SLOT_CREATE_DOCUMENT))?;
    if result.result_code != RESULT_OK {
        if let Some(fd) = result.open_fd {
            close_raw_fd(fd);
        }
        return Ok(None);
    }

    let ActivityResult {
        data_uri,
        clip_uris,
        grant_flags,
        open_fd,
        ..
    } = result;

    let Some(uri) = data_uri.or_else(|| clip_uris.into_iter().next()) else {
        if let Some(fd) = open_fd {
            close_raw_fd(fd);
        }
        return Err(RlobKitError::InvalidUri("No save URI returned".into()));
    };

    if let Some(fd) = open_fd {
        stash_writable_fd_for_uri(&uri, fd);
    }

    if let Err(_err) = take_persistable_uri_permission(&uri, grant_flags) {
        log::warn!(
            "rlobkit-dialogs: failed to persist save URI permission for {}: {}",
            uri,
            grant_flags
        );
    }
    let suggested = opts
        .suggested_name
        .clone()
        .unwrap_or_else(|| "untitled".to_string());
    let name = resolve_display_name(&uri)
        .filter(|name| !name.is_empty())
        .unwrap_or(suggested);
    let mime_type = resolve_mime_type(&uri);
    Ok(Some(PlatformFile::from_uri(name, uri, None, mime_type)))
}

/// Register the Android I/O function pointers with `rlobkit-core`. Call this
/// at app startup (before any `PlatformFile::read_bytes` or `write_bytes` call
/// on a URI-backed file). Safe to call more than once.
pub fn init() {
    set_android_io(android_read_bytes, android_write_bytes);
}

/// Allocate a shared `PendingRequest` + `Condvar` on the heap and publish
/// its address through the `RLOBKIT_PENDING_STATE` symbol so that both the
/// host and plugin `.so`s use the same state for picker result delivery.
pub fn init_shared_pending_state() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let Some(slot) = pending_state_slot() else {
            log::warn!(
                "rlobkit-dialogs: RLOBKIT_PENDING_STATE is not visible; pending state stays per-library"
            );
            return;
        };
        let state = Box::new((Mutex::new(PendingRequest::default()), Condvar::new()));
        let ptr = &*state as *const _ as usize;
        // Only the first library to publish owns the leaked state.
        if slot
            .compare_exchange(
                0,
                ptr,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
            .is_ok()
        {
            std::mem::forget(state);
            log::info!("rlobkit-dialogs: init_shared_pending_state ptr=0x{ptr:x}");
        }
    });
}

/// Initialize the `ndk-context` static from the provided `JavaVM` and `Context`
/// pointers (e.g. `app.vm_as_ptr()` and `app.activity_as_ptr()` from
/// `android-activity`), then register rlobkit's Android I/O callbacks.
/// Safe to call multiple times.
///
/// # Safety
/// `vm` and `context` must be valid pointers provided by the Android runtime
/// for the lifetime of the process.
#[cfg(target_os = "android")]
pub unsafe fn init_with_context(vm: *mut std::ffi::c_void, context: *mut std::ffi::c_void) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        unsafe { ndk_context::initialize_android_context(vm, context) };
    }));
    match result {
        Ok(()) => log::info!("rlobkit-dialogs: ndk-context initialized"),
        Err(_) => log::warn!(
            "rlobkit-dialogs: ndk-context was already initialized by another component; using existing context"
        ),
    }
    init();
}

fn on_activity_result_internal(
    request_code: i32,
    result_code: i32,
    data_uri: Option<String>,
    clip_uris: Vec<String>,
    grant_flags: i32,
    open_fd: Option<i32>,
) {
    log::info!(
        "rlobkit-dialogs: on_activity_result request={request_code} result={result_code} data_uri={} clip_count={} flags=0x{:x} open_fd={}",
        data_uri.is_some(),
        clip_uris.len(),
        grant_flags,
        open_fd.is_some(),
    );
    let (lock, cvar) = pending_state();
    if let Ok(mut guard) = lock.lock() {
        if guard.request_code != Some(request_code) {
            log::warn!(
                "rlobkit-dialogs: ignoring result for request={request_code}, pending={:?}",
                guard.request_code
            );
            drop(guard);
            if let Some(fd) = open_fd {
                close_raw_fd(fd);
            }
            return;
        }

        guard.result = Some(ActivityResult {
            result_code,
            data_uri,
            clip_uris,
            grant_flags,
            open_fd,
        });
        cvar.notify_all();
    }
}

pub fn on_activity_result(
    request_code: i32,
    result_code: i32,
    data_uri: Option<String>,
    clip_uris: Vec<String>,
    grant_flags: i32,
    open_fd: Option<i32>,
) {
    on_activity_result_internal(
        request_code,
        result_code,
        data_uri,
        clip_uris,
        grant_flags,
        open_fd,
    );
}

pub fn on_activity_result_from_intent(
    env: &mut Env<'_>,
    request_code: i32,
    result_code: i32,
    data: JObject<'_>,
) -> Result<(), RlobKitError> {
    log::info!(
        "rlobkit-dialogs: on_activity_result_from_intent request={request_code} result={result_code} null_data={}",
        data.is_null()
    );
    if data.is_null() {
        on_activity_result_internal(request_code, result_code, None, Vec::new(), 0, None);
        return Ok(());
    }

    let intent = Intent::cast_local(env, data).map_err(map_jni_error)?;
    let grant_flags = intent.get_flags(env).map_err(map_jni_error)?;
    let open_fd_key = JString::new(env, EXTRA_OPEN_FD).map_err(map_jni_error)?;
    let open_fd_key_obj: JObject<'_> = open_fd_key.into();
    let open_fd = match env.call_method(
        &intent,
        jni_str!("getIntExtra"),
        jni_sig!("(Ljava/lang/String;I)I"),
        &[JValue::Object(&open_fd_key_obj), JValue::Int(-1)],
    ) {
        Ok(value) => value.i().ok().filter(|value| *value >= 0),
        Err(error) => {
            // Leave no pending Java exception for the calls that follow.
            let _ = env.exception_catch();
            log::warn!("rlobkit-dialogs: could not read the saved fd: {error}");
            None
        }
    };
    log::info!(
        "rlobkit-dialogs: result intent flags=0x{:x} request={request_code} open_fd={}",
        grant_flags,
        open_fd.is_some()
    );

    let parsed = (|| -> Result<(Option<String>, Vec<String>), JniError> {
        let data_uri = intent
            .get_data(env)
            .and_then(|uri| to_uri_string(env, &uri))?;
        let mut clip_uris = Vec::new();
        let clip_data = intent.get_clip_data(env)?;
        if !clip_data.is_null() {
            let count = clip_data.get_item_count(env)?;
            for idx in 0..count {
                let item = clip_data.get_item_at(env, idx)?;
                if item.is_null() {
                    continue;
                }
                let uri = item.get_uri(env)?;
                if let Some(uri) = to_uri_string(env, &uri)? {
                    clip_uris.push(uri);
                }
            }
        }
        Ok((data_uri, clip_uris))
    })();

    match parsed {
        Ok((data_uri, clip_uris)) => {
            on_activity_result_internal(
                request_code,
                result_code,
                data_uri,
                clip_uris,
                grant_flags,
                open_fd,
            );
        }
        Err(error) => {
            // The waiter must still be released and a stashed fd closed.
            if let Some(fd) = open_fd {
                close_raw_fd(fd);
            }
            on_activity_result_internal(request_code, 0, None, Vec::new(), 0, None);
            return Err(map_jni_error(error));
        }
    }

    Ok(())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rust_rlobkit_RlobKitPickerActivity_nativeOnActivityResult(
    mut env: EnvUnowned<'_>,
    _class: jni::objects::JClass<'_>,
    request_code: jni::sys::jint,
    result_code: jni::sys::jint,
    data: JObject<'_>,
) {
    let _ = env.with_env(|env| -> jni::errors::Result<()> {
        on_activity_result_from_intent(env, request_code, result_code, data)
            .map_err(|_error| JniError::JavaException)
    });
}
