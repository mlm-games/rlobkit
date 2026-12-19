//! rlobkit-dialogs: unified file/directory picker and save dialog API.

pub mod blocking;
pub mod mode;
pub mod picker;
pub mod types;

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
mod desktop;

#[cfg(target_arch = "wasm32")]
mod wasm;

#[cfg(target_os = "android")]
mod android;

#[cfg(target_os = "android")]
pub use android::{
    has_local_network_permission, has_record_audio_permission, helper_activity_available_for_host,
    begin_helper_request, cancel_helper_request, init_shared_pending_state, init_with_context, is_device_secure, on_activity_result,
    on_activity_result_from_intent, request_device_credential_blocking,
    request_local_network_permission_blocking, request_notification_permission_blocking,
    request_record_audio_permission_blocking, take_writable_fd_for_uri, wait_for_helper_result,
};

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub use blocking::{
    blocking_open_file, blocking_pick_directory, blocking_pick_files, blocking_save_file,
};

pub use mode::RlobKitMode;
pub use picker::{CaptureOptions, OpenDirectoryOptions, OpenFileOptions, RlobKit, SaveFileOptions};
pub use rlobkit_core::{PlatformDirectory, PlatformFile, RlobKitError};
pub use types::RlobKitType;

/// Register platform-specific I/O callbacks. Must be called once at app
/// startup on Android before any `PlatformFile::read_bytes` or
/// `PlatformFile::write_bytes` is invoked on a URI-backed file. No-op on
/// other platforms.
pub fn init() {
    #[cfg(target_os = "android")]
    {
        android::init();
    }
}

/// Register the host's `JavaVM` / `Context` pointers with `ndk-context` so the
/// Android I/O layer can resolve them. Hosts pass the pointers the Android
/// runtime hands to `android_main`, so they are not required to be `unsafe`.
#[allow(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "hosts pass JavaVM/Context pointers straight from the Android runtime"
)]
pub fn init_with_android_context(
    #[cfg(target_os = "android")] vm: *mut std::ffi::c_void,
    #[cfg(target_os = "android")] context: *mut std::ffi::c_void,
) {
    #[cfg(target_os = "android")]
    {
        unsafe { android::init_with_context(vm, context) };
    }
}
