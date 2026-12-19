use crate::{
    Completion, LocationData, LocationError, LocationObserver, LocationSource, run_completion,
};
use jni::{
    Env, EnvUnowned,
    errors::Error as JniError,
    jni_sig, jni_str,
    objects::{JClass, JDoubleArray, JObject, JString, JValue},
};
use jni_min_helper::{android_context, jni_with_env};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

const PERMISSION_FINE: &str = "android.permission.ACCESS_FINE_LOCATION";
const PERMISSION_COARSE: &str = "android.permission.ACCESS_COARSE_LOCATION";
const EXTRA_REQUEST_CODE: &str = "rust.rlobkit.extra.REQUEST_CODE";
const EXTRA_REQUEST_LOCATION_PERMISSION: &str = "rust.rlobkit.extra.REQUEST_LOCATION_PERMISSION";
const HELPER_ACTIVITY: &str = "rust.rlobkit.RlobKitPickerActivity";
const LOCATION_REQUEST_CODE: i32 = 41007;
const FLAG_ACTIVITY_NEW_TASK: i32 = 0x10000000;
const PERMISSION_GRANTED: i32 = 0;

static OBSERVER: OnceLock<Mutex<Option<Arc<dyn LocationObserver>>>> = OnceLock::new();

fn observer_slot() -> &'static Mutex<Option<Arc<dyn LocationObserver>>> {
    OBSERVER.get_or_init(|| Mutex::new(None))
}

static ONE_SHOT_OBSERVER: OnceLock<Mutex<Option<Arc<dyn LocationObserver>>>> = OnceLock::new();

fn lock_one_shot_observer() -> std::sync::MutexGuard<'static, Option<Arc<dyn LocationObserver>>> {
    ONE_SHOT_OBSERVER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_observer() -> std::sync::MutexGuard<'static, Option<Arc<dyn LocationObserver>>> {
    observer_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn with_env<T>(f: impl FnOnce(&mut Env<'_>) -> Result<T, JniError>) -> Result<T, LocationError> {
    jni_with_env(f).map_err(|error| LocationError::Unavailable(format!("{error}")))
}

fn current_context<'a>(env: &mut Env<'a>) -> Result<JObject<'a>, JniError> {
    env.new_local_ref(android_context())
}

fn location_helper_class<'a>(env: &mut Env<'a>) -> Result<JClass<'a>, JniError> {
    let context = current_context(env)?;
    let loader = env
        .call_method(
            &context,
            jni_str!("getClassLoader"),
            jni_sig!("()Ljava/lang/ClassLoader;"),
            &[],
        )?
        .l()?;
    let name = JString::new(env, "rust.rlobkit.LocationHelper")?;
    let class = env.call_method(
        &loader,
        jni_str!("loadClass"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
        &[JValue::Object(&name.into())],
    )?;
    JClass::cast_local(env, class.l()?)
}

fn check_permission(env: &mut Env<'_>, permission: &str) -> Result<bool, JniError> {
    let context = current_context(env)?;
    let permission = JString::new(env, permission)?;
    let granted = env
        .call_method(
            &context,
            jni_str!("checkSelfPermission"),
            jni_sig!("(Ljava/lang/String;)I"),
            &[JValue::Object(&permission.into())],
        )?
        .i()?;
    Ok(granted == PERMISSION_GRANTED)
}

fn has_permission_impl() -> Result<bool, LocationError> {
    with_env(|env| {
        Ok(check_permission(env, PERMISSION_FINE)? || check_permission(env, PERMISSION_COARSE)?)
    })
}

fn request_permission_impl() -> Result<bool, LocationError> {
    if has_permission_impl()? {
        return Ok(true);
    }
    rlobkit_dialogs::begin_helper_request(LOCATION_REQUEST_CODE)
        .map_err(|error| LocationError::Unavailable(error.to_string()))?;
    let launched = with_env(|env| {
        let context = current_context(env)?;
        let package_name = env
            .call_method(
                &context,
                jni_str!("getPackageName"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let package_name = JString::cast_local(env, package_name)?;
        let class_name = JString::new(env, HELPER_ACTIVITY)?;
        let intent_class = env.find_class(jni_str!("android/content/Intent"))?;
        let intent = env.new_object(intent_class, jni_sig!("()V"), &[] as &[JValue<'_>])?;
        let _ = env.call_method(
            &intent,
            jni_str!("setClassName"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
            &[
                JValue::Object(&package_name.into()),
                JValue::Object(&class_name.into()),
            ],
        )?;
        let key_code = JString::new(env, EXTRA_REQUEST_CODE)?;
        let _ = env.call_method(
            &intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;I)Landroid/content/Intent;"),
            &[
                JValue::Object(&key_code.into()),
                JValue::Int(LOCATION_REQUEST_CODE),
            ],
        )?;
        let key_permission = JString::new(env, EXTRA_REQUEST_LOCATION_PERMISSION)?;
        let _ = env.call_method(
            &intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Z)Landroid/content/Intent;"),
            &[
                JValue::Object(&key_permission.into()),
                JValue::Bool(true as _),
            ],
        )?;
        let _ = env.call_method(
            &intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
        )?;
        env.call_method(
            &context,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    });
    if let Err(error) = launched {
        rlobkit_dialogs::cancel_helper_request();
        return Err(error);
    }
    let granted = rlobkit_dialogs::wait_for_helper_result(LOCATION_REQUEST_CODE)
        .map_err(|error| LocationError::Unavailable(error.to_string()))?;
    Ok(granted || has_permission_impl()?)
}

fn last_known() -> Result<Option<LocationData>, LocationError> {
    with_env(|env| {
        let context = current_context(env)?;
        let helper_class = location_helper_class(env)?;
        let result = env
            .call_static_method(
                helper_class,
                jni_str!("lastKnown"),
                jni_sig!("(Landroid/content/Context;)[D"),
                &[JValue::Object(&context)],
            )?
            .l()?;
        if result.is_null() {
            return Ok(None);
        }
        let values = JDoubleArray::cast_local(env, result)?;
        let elements = unsafe { values.get_elements(env, jni::elements::ReleaseMode::NoCopyBack)? };
        let get = |index: usize| elements.get(index).copied().unwrap_or(f64::NAN);
        let latitude = get(0);
        let longitude = get(1);
        if !latitude.is_finite() || !longitude.is_finite() {
            return Ok(None);
        }
        let accuracy = get(2);
        let altitude = get(3);
        let speed = get(4);
        let bearing = get(5);
        Ok(Some(LocationData {
            latitude,
            longitude,
            accuracy: (!accuracy.is_nan()).then_some(accuracy as f32),
            altitude: (!altitude.is_nan()).then_some(altitude),
            speed: (!speed.is_nan()).then_some(speed as f32),
            bearing: (!bearing.is_nan()).then_some(bearing as f32),
        }))
    })
}

fn start_helper_updates() -> Result<(), LocationError> {
    with_env(|env| {
        let context = current_context(env)?;
        let helper_class = location_helper_class(env)?;
        env.call_static_method(
            helper_class,
            jni_str!("startService"),
            jni_sig!("(Landroid/content/Context;I)V"),
            &[JValue::Object(&context), JValue::Int(1)],
        )?;
        Ok(())
    })
}

fn start_one_shot() -> Result<(), LocationError> {
    with_env(|env| {
        let context = current_context(env)?;
        let helper_class = location_helper_class(env)?;
        env.call_static_method(
            helper_class,
            jni_str!("startOneShot"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(&context)],
        )?;
        Ok(())
    })
}

fn stop_one_shot() {
    let _ = with_env(|env| {
        let context = current_context(env)?;
        let helper_class = location_helper_class(env)?;
        env.call_static_method(
            helper_class,
            jni_str!("stopOneShot"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(&context)],
        )?;
        Ok(())
    });
}

fn stop_helper_updates() {
    let _ = with_env(|env| {
        let context = current_context(env)?;
        let helper_class = location_helper_class(env)?;
        env.call_static_method(
            helper_class,
            jni_str!("stopService"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(&context)],
        )?;
        let helper_class = location_helper_class(env)?;
        env.call_static_method(
            helper_class,
            jni_str!("stopUpdates"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(&context)],
        )?;
        Ok(())
    });
}

struct OneShot {
    state: Mutex<Option<Result<LocationData, String>>>,
    ready: Condvar,
}

impl LocationObserver for OneShot {
    fn on_location(&self, location: LocationData) {
        *self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Ok(location));
        self.ready.notify_all();
    }

    fn on_error(&self, message: String) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.is_none() {
            *state = Some(Err(message));
        }
        drop(state);
        self.ready.notify_all();
    }
}

pub struct AndroidLocationSource;

impl AndroidLocationSource {
    pub fn new() -> Self {
        Self
    }

    fn help_start(&self, observer: Arc<dyn LocationObserver>) -> Result<(), LocationError> {
        if !self.has_permission() {
            return Err(LocationError::PermissionDenied);
        }
        *lock_observer() = Some(observer);
        match start_helper_updates() {
            Ok(()) => Ok(()),
            Err(error) => {
                *lock_observer() = None;
                Err(error)
            }
        }
    }
}

impl LocationSource for AndroidLocationSource {
    fn is_supported(&self) -> bool {
        true
    }

    fn can_send(&self) -> bool {
        true
    }

    fn is_foreground(&self) -> bool {
        true
    }

    fn has_permission(&self) -> bool {
        has_permission_impl().unwrap_or(false)
    }

    fn request_permission(self: Arc<Self>, completion: Completion<bool>) {
        std::thread::spawn(move || run_completion(&completion, self.request_permission_blocking()));
    }

    fn current_location(
        self: Arc<Self>,
        completion: Completion<Result<LocationData, LocationError>>,
    ) {
        std::thread::spawn(move || run_completion(&completion, self.current_location_blocking()));
    }

    fn start_updates(&self, observer: Arc<dyn LocationObserver>) -> Result<(), LocationError> {
        self.help_start(observer)
    }

    fn stop_updates(&self) {
        stop_helper_updates();
        *lock_observer() = None;
    }
}

impl AndroidLocationSource {
    fn request_permission_blocking(&self) -> bool {
        request_permission_impl().unwrap_or(false)
    }

    fn current_location_blocking(&self) -> Result<LocationData, LocationError> {
        if !self.has_permission() {
            return Err(LocationError::PermissionDenied);
        }
        if let Some(location) = last_known()? {
            return Ok(location);
        }
        let one_shot = Arc::new(OneShot {
            state: Mutex::new(None),
            ready: Condvar::new(),
        });
        *lock_one_shot_observer() = Some(one_shot.clone());
        if let Err(error) = start_one_shot() {
            *lock_one_shot_observer() = None;
            return Err(error);
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        let result = {
            let mut state = one_shot
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            while state.is_none() {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                let (guard, _) = one_shot
                    .ready
                    .wait_timeout(state, remaining)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state = guard;
            }
            state.take()
        };
        stop_one_shot();
        *lock_one_shot_observer() = None;
        match result {
            Some(Ok(location)) => Ok(location),
            Some(Err(message)) => Err(LocationError::Unavailable(message)),
            None => Err(LocationError::Timeout),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rust_rlobkit_LocationHelper_nativeOnLocation(
    _env: EnvUnowned<'_>,
    _class: JClass<'_>,
    latitude: jni::sys::jdouble,
    longitude: jni::sys::jdouble,
    accuracy: jni::sys::jfloat,
    has_accuracy: jni::sys::jboolean,
    altitude: jni::sys::jdouble,
    has_altitude: jni::sys::jboolean,
    speed: jni::sys::jfloat,
    has_speed: jni::sys::jboolean,
    bearing: jni::sys::jfloat,
    has_bearing: jni::sys::jboolean,
) {
    let observer = lock_observer().clone();
    if let Some(observer) = observer {
        observer.on_location(LocationData {
            latitude,
            longitude,
            accuracy: has_accuracy.then_some(accuracy),
            altitude: has_altitude.then_some(altitude),
            speed: has_speed.then_some(speed),
            bearing: has_bearing.then_some(bearing),
        });
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rust_rlobkit_LocationHelper_nativeOnError(
    mut env: EnvUnowned<'_>,
    _class: JClass<'_>,
    message: JString<'_>,
) {
    let _ = env.with_env(|env| -> Result<(), JniError> {
        let observer = lock_observer().clone();
        if let Some(observer) = observer {
            let text: String = env
                .get_string(&message)
                .map(|value| value.to_string())
                .unwrap_or_else(|_| "Location provider error".to_string());
            observer.on_error(text);
        }
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rust_rlobkit_LocationHelper_nativeOnLocationOneShot(
    _env: EnvUnowned<'_>,
    _class: JClass<'_>,
    latitude: jni::sys::jdouble,
    longitude: jni::sys::jdouble,
    accuracy: jni::sys::jfloat,
    has_accuracy: jni::sys::jboolean,
    altitude: jni::sys::jdouble,
    has_altitude: jni::sys::jboolean,
    speed: jni::sys::jfloat,
    has_speed: jni::sys::jboolean,
    bearing: jni::sys::jfloat,
    has_bearing: jni::sys::jboolean,
) {
    let observer = lock_one_shot_observer().clone();
    if let Some(observer) = observer {
        observer.on_location(LocationData {
            latitude,
            longitude,
            accuracy: has_accuracy.then_some(accuracy),
            altitude: has_altitude.then_some(altitude),
            speed: has_speed.then_some(speed),
            bearing: has_bearing.then_some(bearing),
        });
    }
}
