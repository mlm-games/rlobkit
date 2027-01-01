use crate::subscriber::Subscriber;
use ndk::native_window::NativeWindow;
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub enum BubbleEvent {
    Created { native_window: NativeWindow },
    Changed { width: u32, height: u32 },
    Destroyed,
    Touch { action: i32, id: i32, x: f32, y: f32, time_ms: i64 },
}

static SUBSCRIBER: Subscriber<BubbleEvent> = Subscriber::new();
static INTENT_DATA: Mutex<String> = Mutex::new(String::new());

pub fn bubble_intent_data() -> String {
    INTENT_DATA
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn set_intent_data(data: String) {
    *INTENT_DATA.lock().unwrap_or_else(|e| e.into_inner()) = data;
}

pub fn set_on_bubble_event(callback: impl Fn(BubbleEvent) + Send + Sync + 'static) {
    SUBSCRIBER.set(callback);
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
pub(crate) fn surface_created(
    env: &mut jni::Env<'_>,
    surface: jni::sys::jobject,
    intent_data: String,
) -> bool {
    let Some(native_window) = (unsafe {
        NativeWindow::from_surface(env.get_raw().cast(), surface.cast())
    }) else {
        return false;
    };
    *INTENT_DATA.lock().unwrap_or_else(|e| e.into_inner()) = intent_data;
    if SUBSCRIBER.notify(BubbleEvent::Created { native_window }) {
        true
    } else {
        log::warn!("bubble surface created without a registered renderer");
        INTENT_DATA.lock().unwrap_or_else(|e| e.into_inner()).clear();
        false
    }
}

pub(crate) fn surface_changed(width: u32, height: u32) {
    log::info!("bubble surface changed: {width}x{height}");
    SUBSCRIBER.notify(BubbleEvent::Changed { width, height });
}

pub(crate) fn surface_destroyed() {
    log::info!("bubble surface destroyed");
    INTENT_DATA.lock().unwrap_or_else(|e| e.into_inner()).clear();
    SUBSCRIBER.notify(BubbleEvent::Destroyed);
}

pub(crate) fn touch(action: i32, id: i32, x: f32, y: f32, time_ms: i64) {
    SUBSCRIBER.notify(BubbleEvent::Touch { action, id, x, y, time_ms });
}
