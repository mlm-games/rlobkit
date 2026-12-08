//! Platform location source: current fix, continuous updates, permissions.

use std::fmt;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub struct LocationData {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy: Option<f32>,
    pub altitude: Option<f64>,
    pub speed: Option<f32>,
    pub bearing: Option<f32>,
}

impl LocationData {
    pub fn geo_uri(&self) -> String {
        format!("geo:{},{}", self.latitude, self.longitude)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LocationError {
    PermissionDenied,
    NotSupported,
    Timeout,
    Unavailable(String),
}

impl fmt::Display for LocationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LocationError::PermissionDenied => write!(f, "Location permission denied"),
            LocationError::NotSupported => write!(f, "Location is not supported on this platform"),
            LocationError::Timeout => write!(f, "Location timed out"),
            LocationError::Unavailable(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for LocationError {}

pub trait LocationObserver: Send + Sync {
    fn on_location(&self, location: LocationData);
    fn on_error(&self, message: String);
}

pub type Completion<T> = Arc<Mutex<Option<Box<dyn FnOnce(T) + Send + Sync>>>>;

pub fn completion_of<T: Send + 'static>(
    completion: impl FnOnce(T) + Send + Sync + 'static,
) -> Completion<T> {
    Arc::new(Mutex::new(Some(Box::new(completion))))
}

pub fn run_completion<T>(completion: &Completion<T>, value: T) {
    let taken = completion
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    if let Some(completion) = taken {
        completion(value);
    }
}

pub trait LocationSource: Send + Sync {
    fn is_supported(&self) -> bool;
    fn can_send(&self) -> bool;
    fn is_foreground(&self) -> bool;
    fn has_permission(&self) -> bool;
    fn request_permission(self: Arc<Self>, completion: Completion<bool>);
    fn current_location(
        self: Arc<Self>,
        completion: Completion<Result<LocationData, LocationError>>,
    );
    fn start_updates(&self, observer: Arc<dyn LocationObserver>) -> Result<(), LocationError>;
    fn stop_updates(&self);
}

struct UnsupportedSource;

impl LocationSource for UnsupportedSource {
    fn is_supported(&self) -> bool {
        false
    }
    fn can_send(&self) -> bool {
        false
    }
    fn is_foreground(&self) -> bool {
        true
    }
    fn has_permission(&self) -> bool {
        false
    }
    fn request_permission(self: Arc<Self>, completion: Completion<bool>) {
        run_completion(&completion, false);
    }
    fn current_location(
        self: Arc<Self>,
        completion: Completion<Result<LocationData, LocationError>>,
    ) {
        run_completion(&completion, Err(LocationError::NotSupported));
    }
    fn start_updates(&self, _observer: Arc<dyn LocationObserver>) -> Result<(), LocationError> {
        Err(LocationError::NotSupported)
    }
    fn stop_updates(&self) {}
}

#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
mod desktop;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub fn location_source() -> Arc<dyn LocationSource> {
    #[cfg(target_os = "android")]
    {
        return Arc::new(android::AndroidLocationSource::new());
    }
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        return Arc::new(desktop::DesktopLocationSource::new());
    }
    #[cfg(target_arch = "wasm32")]
    {
        return Arc::new(wasm::WasmLocationSource::new());
    }
    #[allow(unreachable_code)]
    Arc::new(UnsupportedSource)
}
