use crate::{
    Completion, LocationData, LocationError, LocationObserver, LocationSource, completion_of,
    run_completion,
};
use std::sync::{Arc, Mutex};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::Geolocation;

struct WasmState {
    observer: Option<Arc<dyn LocationObserver>>,
    watch_id: Option<i32>,
    success_closure: Option<Closure<dyn FnMut(JsValue)>>,
    error_closure: Option<Closure<dyn FnMut(JsValue)>>,
}

pub struct WasmLocationSource {
    state: Arc<Mutex<WasmState>>,
}

fn lock_state(state: &Arc<Mutex<WasmState>>) -> std::sync::MutexGuard<'_, WasmState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl WasmLocationSource {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(WasmState {
                observer: None,
                watch_id: None,
                success_closure: None,
                error_closure: None,
            })),
        }
    }

    fn geolocation(&self) -> Result<Geolocation, LocationError> {
        let window = web_sys::window().ok_or(LocationError::NotSupported)?;
        window
            .navigator()
            .geolocation()
            .map_err(|_| LocationError::NotSupported)
    }

    fn foreground_error() -> LocationError {
        LocationError::Unavailable("Keep the app open to share live location".to_string())
    }

    fn stop_watch(&self) {
        let watch_id = {
            let mut state = lock_state(&self.state);
            state.observer = None;
            state.success_closure = None;
            state.error_closure = None;
            state.watch_id.take()
        };
        if let (Some(watch_id), Ok(geolocation)) = (watch_id, self.geolocation()) {
            geolocation.clear_watch(watch_id);
        }
    }
}

fn reflect_number(object: &JsValue, field: &str) -> Option<f64> {
    js_sys::Reflect::get(object, &JsValue::from_str(field))
        .ok()
        .and_then(|value| value.as_f64())
}

fn position_to_data(value: &JsValue) -> Result<LocationData, LocationError> {
    let coords = js_sys::Reflect::get(value, &JsValue::from_str("coords"))
        .map_err(|_| LocationError::Unavailable("Invalid position".to_string()))?;
    let required = |field: &str| -> Result<f64, LocationError> {
        reflect_number(&coords, field)
            .ok_or_else(|| LocationError::Unavailable("Invalid position".to_string()))
    };
    Ok(LocationData {
        latitude: required("latitude")?,
        longitude: required("longitude")?,
        accuracy: reflect_number(&coords, "accuracy").map(|v| v as f32),
        altitude: reflect_number(&coords, "altitude"),
        speed: reflect_number(&coords, "speed").map(|v| v as f32),
        bearing: reflect_number(&coords, "heading").map(|v| v as f32),
    })
}

fn error_to_location_error(value: &JsValue) -> LocationError {
    let code = reflect_number(value, "code").unwrap_or(0.0) as i32;
    let message = js_sys::Reflect::get(value, &JsValue::from_str("message"))
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_else(|| "Location unavailable".to_string());
    match code {
        1 => LocationError::PermissionDenied,
        2 => LocationError::Unavailable("Position unavailable".to_string()),
        3 => LocationError::Timeout,
        _ => LocationError::Unavailable(message),
    }
}

unsafe impl Send for WasmLocationSource {}
unsafe impl Sync for WasmLocationSource {}

impl LocationSource for WasmLocationSource {
    fn is_supported(&self) -> bool {
        self.geolocation().is_ok()
    }

    fn can_send(&self) -> bool {
        self.is_supported()
    }

    fn is_foreground(&self) -> bool {
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return true;
        };
        js_sys::Reflect::get(&document, &JsValue::from_str("visibilityState"))
            .ok()
            .and_then(|value| value.as_string())
            .is_some_and(|state| state == "visible")
    }

    fn has_permission(&self) -> bool {
        false
    }

    fn request_permission(self: Arc<Self>, completion: Completion<bool>) {
        let this = self.clone();
        this.current_location(completion_of(
            move |result: Result<LocationData, LocationError>| {
                run_completion(&completion, result.is_ok());
            },
        ));
    }

    fn current_location(
        self: Arc<Self>,
        completion: Completion<Result<LocationData, LocationError>>,
    ) {
        if !self.is_foreground() {
            run_completion(&completion, Err(Self::foreground_error()));
            return;
        }
        let Ok(geolocation) = self.geolocation() else {
            run_completion(&completion, Err(LocationError::NotSupported));
            return;
        };
        let pending: Arc<Mutex<Option<Completion<Result<LocationData, LocationError>>>>> =
            Arc::new(Mutex::new(Some(completion)));
        let success_pending = pending.clone();
        // `once_into_js` hands ownership to JavaScript: the callbacks are
        // released when the browser drops them instead of leaking forever.
        let on_success = Closure::once_into_js(Box::new(move |value: JsValue| {
            let taken = success_pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
            if let Some(completion) = taken {
                run_completion(&completion, position_to_data(&value));
            }
        }) as Box<dyn FnOnce(JsValue)>);
        let error_pending = pending.clone();
        let on_error = Closure::once_into_js(Box::new(move |value: JsValue| {
            let taken = error_pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
            if let Some(completion) = taken {
                run_completion(&completion, Err(error_to_location_error(&value)));
            }
        }) as Box<dyn FnOnce(JsValue)>);
        if geolocation
            .get_current_position_with_error_callback(
                on_success.unchecked_ref(),
                Some(on_error.unchecked_ref()),
            )
            .is_err()
        {
            let taken = pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
            if let Some(completion) = taken {
                run_completion(&completion, Err(LocationError::NotSupported));
            }
        }
    }

    fn start_updates(&self, observer: Arc<dyn LocationObserver>) -> Result<(), LocationError> {
        if !self.is_foreground() {
            return Err(Self::foreground_error());
        }
        let geolocation = self.geolocation()?;
        self.stop_watch();
        let state = self.state.clone();
        let on_success = Closure::wrap(Box::new(move |value: JsValue| {
            let observer = lock_state(&state).observer.clone();
            if let Some(observer) = observer {
                match position_to_data(&value) {
                    Ok(location) => observer.on_location(location),
                    Err(error) => observer.on_error(error.to_string()),
                }
            }
        }) as Box<dyn FnMut(JsValue)>);
        let error_state = self.state.clone();
        let on_error = Closure::wrap(Box::new(move |value: JsValue| {
            let observer = lock_state(&error_state).observer.clone();
            if let Some(observer) = observer {
                observer.on_error(error_to_location_error(&value).to_string());
            }
        }) as Box<dyn FnMut(JsValue)>);
        let watch_id = geolocation
            .watch_position_with_error_callback(
                on_success.as_ref().unchecked_ref(),
                Some(on_error.as_ref().unchecked_ref()),
            )
            .map_err(|_| LocationError::NotSupported)?;
        let mut state = lock_state(&self.state);
        state.observer = Some(observer);
        state.watch_id = Some(watch_id);
        state.success_closure = Some(on_success);
        state.error_closure = Some(on_error);
        Ok(())
    }

    fn stop_updates(&self) {
        self.stop_watch();
    }
}
