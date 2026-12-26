use crate::subscriber::Subscriber;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Debug)]
pub enum BubbleEvent {
    Created {
        native_window: usize,
        intent_data: String,
    },
    Changed {
        width: u32,
        height: u32,
    },
    Destroyed,
    Touch {
        action: i32,
        x: f32,
        y: f32,
    },
}

static SUBSCRIBER: Subscriber<BubbleEvent> = Subscriber::new();
static ACTIVE_WINDOW: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" {
    fn ANativeWindow_fromSurface(env: *mut c_void, surface: *mut c_void) -> *mut c_void;
    fn ANativeWindow_release(window: *mut c_void);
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
    let ptr =
        unsafe { ANativeWindow_fromSurface(env.get_raw() as *mut c_void, surface as *mut c_void) };
    if ptr.is_null() {
        return false;
    }
    let previous = ACTIVE_WINDOW.swap(ptr as usize, Ordering::AcqRel);
    if previous != 0 {
        unsafe { ANativeWindow_release(previous as *mut c_void) };
    }
    SUBSCRIBER.notify(BubbleEvent::Created {
        native_window: ptr as usize,
        intent_data,
    });
    true
}

pub(crate) fn surface_changed(width: u32, height: u32) {
    SUBSCRIBER.notify(BubbleEvent::Changed { width, height });
}

pub(crate) fn surface_destroyed() {
    ACTIVE_WINDOW.store(0, Ordering::Release);
    SUBSCRIBER.notify(BubbleEvent::Destroyed);
}

pub(crate) fn touch(action: i32, x: f32, y: f32) {
    SUBSCRIBER.notify(BubbleEvent::Touch { action, x, y });
}
