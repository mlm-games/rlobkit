use crate::subscriber::Subscriber;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug)]
pub enum BubbleEvent {
    Created { native_window: usize },
    Changed { width: u32, height: u32 },
    Destroyed,
    Touch { action: i32, x: f32, y: f32 },
}

static SUBSCRIBER: Subscriber<BubbleEvent> = Subscriber::new();
static ACTIVE_WINDOW: Mutex<Option<ndk::native_window::NativeWindow>> = Mutex::new(None);

pub fn set_on_bubble_event(callback: impl Fn(BubbleEvent) + Send + Sync + 'static) {
    SUBSCRIBER.set(move |event| callback(*event));
}

#[cfg(all(feature = "jni-bridge", target_os = "android"))]
pub(crate) fn surface_created(env: &mut jni::Env<'_>, surface: jni::sys::jobject) -> bool {
    let window = unsafe { ndk::native_window::NativeWindow::from_surface(env.as_raw(), surface) };
    let Some(window) = window else {
        return false;
    };
    let ptr = window.ptr().as_ptr() as usize;
    if let Ok(mut active) = ACTIVE_WINDOW.lock() {
        *active = Some(window);
    }
    SUBSCRIBER.notify(BubbleEvent::Created { native_window: ptr });
    true
}

pub(crate) fn surface_changed(width: u32, height: u32) {
    SUBSCRIBER.notify(BubbleEvent::Changed { width, height });
}

pub(crate) fn surface_destroyed() {
    if let Ok(mut active) = ACTIVE_WINDOW.lock() {
        *active = None;
    }
    SUBSCRIBER.notify(BubbleEvent::Destroyed);
}

pub(crate) fn touch(action: i32, x: f32, y: f32) {
    SUBSCRIBER.notify(BubbleEvent::Touch { action, x, y });
}
