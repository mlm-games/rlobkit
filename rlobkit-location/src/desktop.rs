use crate::{
    Completion, LocationData, LocationError, LocationObserver, LocationSource, run_completion,
};
use robius_location::{Handler, Location};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

#[cfg(any(target_os = "macos", target_os = "linux"))]
use robius_location::{Access, Accuracy, Manager};

struct ObserverSlot {
    observer: Mutex<Option<Arc<dyn LocationObserver>>>,
}

impl ObserverSlot {
    fn set(&self, observer: Arc<dyn LocationObserver>) {
        *lock(&self.observer) = Some(observer);
    }

    fn take(&self) -> Option<Arc<dyn LocationObserver>> {
        lock(&self.observer).take()
    }

    fn clear(&self) {
        *lock(&self.observer) = None;
    }

    fn location(&self, update: LocationData) {
        let observer = lock(&self.observer).clone();
        if let Some(observer) = observer {
            observer.on_location(update);
        }
    }

    fn error(&self, message: String) {
        let observer = lock(&self.observer).clone();
        if let Some(observer) = observer {
            observer.on_error(message);
        }
    }
}

struct DesktopLocationHandler {
    slot: Arc<ObserverSlot>,
}

impl Handler for DesktopLocationHandler {
    fn handle(&self, location: Location<'_>) {
        let coordinates = match location.coordinates() {
            Ok(coordinates) => coordinates,
            Err(error) => {
                self.slot
                    .error(format!("Could not read location coordinates: {error:?}"));
                return;
            }
        };
        self.slot.location(LocationData {
            latitude: coordinates.latitude,
            longitude: coordinates.longitude,
            accuracy: None,
            altitude: location.altitude().ok(),
            speed: location.speed().ok().map(|v| v as f32),
            bearing: location.bearing().ok().map(|v| v as f32),
        });
    }

    fn error(&self, error: robius_location::Error) {
        self.slot.error(location_error_message(error));
    }
}

fn location_error(error: robius_location::Error) -> LocationError {
    match error {
        robius_location::Error::AuthorizationDenied => LocationError::PermissionDenied,
        error => LocationError::Unavailable(format!("{error:?}")),
    }
}

fn location_error_message(error: robius_location::Error) -> String {
    match error {
        robius_location::Error::AuthorizationDenied => "Location permission denied".to_string(),
        robius_location::Error::PermanentlyUnavailable => {
            "Location services are unavailable".to_string()
        }
        robius_location::Error::TemporarilyUnavailable => {
            "Location is temporarily unavailable".to_string()
        }
        error => format!("Location provider error: {error:?}"),
    }
}

pub struct DesktopLocationSource {
    slot: Arc<ObserverSlot>,
    backend: Backend,
    running: std::sync::atomic::AtomicBool,
}

impl DesktopLocationSource {
    pub fn new() -> Self {
        Self {
            slot: Arc::new(ObserverSlot {
                observer: Mutex::new(None),
            }),
            backend: Backend::new(),
            running: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn start(&self, observer: Arc<dyn LocationObserver>) -> Result<(), LocationError> {
        self.slot.set(observer);
        if self.running.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Ok(());
        }
        if let Err(error) = self.backend.start(self.slot.clone()) {
            self.slot.clear();
            self.running.store(false, std::sync::atomic::Ordering::SeqCst);
            return Err(error);
        }
        Ok(())
    }

    fn stop(&self) {
        if self.running.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.backend.stop();
        }
        self.slot.clear();
    }
}

struct OneShot {
    state: Mutex<Option<Result<LocationData, String>>>,
    ready: Condvar,
}

impl LocationObserver for OneShot {
    fn on_location(&self, location: LocationData) {
        *lock(&self.state) = Some(Ok(location));
        self.ready.notify_all();
    }

    fn on_error(&self, message: String) {
        let mut state = lock(&self.state);
        if state.is_none() {
            *state = Some(Err(message));
        }
        drop(state);
        self.ready.notify_all();
    }
}

impl LocationSource for DesktopLocationSource {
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
        true
    }

    fn request_permission(self: Arc<Self>, completion: Completion<bool>) {
        std::thread::spawn(move || {
            run_completion(&completion, self.current_location_blocking().is_ok())
        });
    }

    fn current_location(
        self: Arc<Self>,
        completion: Completion<Result<LocationData, LocationError>>,
    ) {
        std::thread::spawn(move || run_completion(&completion, self.current_location_blocking()));
    }

    fn start_updates(&self, observer: Arc<dyn LocationObserver>) -> Result<(), LocationError> {
        self.start(observer)
    }

    fn stop_updates(&self) {
        self.stop()
    }
}

impl DesktopLocationSource {
    fn current_location_blocking(&self) -> Result<LocationData, LocationError> {
        let one_shot = Arc::new(OneShot {
            state: Mutex::new(None),
            ready: Condvar::new(),
        });
        // A one-shot must not tear down live updates: keep the running
        // observer and put it back afterwards.
        let previous = self.slot.take();
        let was_running = self.running.load(std::sync::atomic::Ordering::SeqCst);
        if let Err(error) = self.start(one_shot.clone()) {
            if let Some(previous) = previous {
                self.slot.set(previous);
            }
            return Err(error);
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let result = {
            let mut state = lock(&one_shot.state);
            while state.is_none() {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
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
        if was_running {
            match previous {
                Some(observer) => self.slot.set(observer),
                None => self.stop(),
            }
        } else {
            self.stop();
        }
        match result {
            Some(Ok(location)) => Ok(location),
            Some(Err(message)) => Err(LocationError::Unavailable(message)),
            None => Err(LocationError::Timeout),
        }
    }
}

impl Drop for DesktopLocationSource {
    fn drop(&mut self) {
        self.backend.stop();
        self.slot.clear();
    }
}

// macOS: robius's Manager is main-thread-only (!Send + !Sync), so it lives in
// a MainThreadBound and is only touched inside run_on_main.
#[cfg(target_os = "macos")]
struct Backend {
    manager: Mutex<Option<dispatch2::MainThreadBound<Manager>>>,
}

#[cfg(target_os = "macos")]
impl Backend {
    fn new() -> Self {
        Self {
            manager: Mutex::new(None),
        }
    }

    fn start(&self, slot: Arc<ObserverSlot>) -> Result<(), LocationError> {
        dispatch2::run_on_main(|mtm| {
            let mut manager = lock(&self.manager);
            if manager.is_none() {
                let created = Manager::new(DesktopLocationHandler { slot })?;
                *manager = Some(dispatch2::MainThreadBound::new(created, mtm));
            }
            let inner = manager
                .as_mut()
                .ok_or(robius_location::Error::PermanentlyUnavailable)?;
            let inner = inner.get_mut(mtm);
            inner.request_authorization(Access::Background, Accuracy::Precise)?;
            inner.start_updates()
        })
        .map_err(location_error)
    }

    fn stop(&self) {
        dispatch2::run_on_main(|mtm| {
            let mut manager = lock(&self.manager);
            if let Some(bound) = manager.as_mut() {
                let _ = bound.get_mut(mtm).stop_updates();
            }
        });
    }
}

// Windows: the Manager holds non-Send COM handlers and there is no main-thread
// dispatcher, so a dedicated thread owns it and calls go through an mpsc channel.
#[cfg(target_os = "windows")]
struct Backend {
    worker: Mutex<Option<windows_worker::Worker>>,
}

#[cfg(target_os = "windows")]
impl Backend {
    fn new() -> Self {
        Self {
            worker: Mutex::new(None),
        }
    }

    fn start(&self, slot: Arc<ObserverSlot>) -> Result<(), LocationError> {
        if lock(&self.worker).is_none() {
            *lock(&self.worker) = Some(windows_worker::Worker::spawn());
        }
        let worker = lock(&self.worker);
        match worker.as_ref() {
            Some(worker) => worker.start(slot),
            None => Err(LocationError::Unavailable(
                "location worker is unavailable".into(),
            )),
        }
    }

    fn stop(&self) {
        if let Some(worker) = lock(&self.worker).as_ref() {
            worker.stop();
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_worker {
    use super::{DesktopLocationHandler, ObserverSlot, location_error};
    use crate::LocationError;
    use robius_location::{Access, Accuracy, Error, Manager};
    use std::sync::{
        Arc,
        mpsc::{self, Sender},
    };
    use std::thread;

    enum Command {
        Start {
            slot: Arc<ObserverSlot>,
            reply: Sender<Result<(), Error>>,
        },
        Stop,
    }

    pub struct Worker {
        tx: Sender<Command>,
    }

    impl Worker {
        pub fn spawn() -> Self {
            let (tx, rx) = mpsc::channel::<Command>();
            thread::spawn(move || {
                let mut manager: Option<Manager> = None;
                let mut manager_slot: Option<Arc<ObserverSlot>> = None;
                for command in rx {
                    match command {
                        Command::Start { slot, reply } => {
                            let needs_recreate = match (&manager, &manager_slot) {
                                (Some(_), Some(current)) => !Arc::ptr_eq(current, &slot),
                                _ => true,
                            };
                            if needs_recreate {
                                if let Some(previous) = manager.as_mut() {
                                    let _ = previous.stop_updates();
                                }
                                manager = None;
                                manager_slot = None;
                            }
                            if manager.is_none() {
                                match Manager::new(DesktopLocationHandler { slot: slot.clone() }) {
                                    Ok(created) => {
                                        manager = Some(created);
                                        manager_slot = Some(slot);
                                    }
                                    Err(error) => {
                                        let _ = reply.send(Err(error));
                                        continue;
                                    }
                                }
                            }
                            let result = (|| {
                                let inner =
                                    manager.as_mut().ok_or(Error::PermanentlyUnavailable)?;
                                inner
                                    .request_authorization(Access::Background, Accuracy::Precise)?;
                                inner.start_updates()
                            })();
                            let _ = reply.send(result);
                        }
                        Command::Stop => {
                            if let Some(inner) = manager.as_mut() {
                                let _ = inner.stop_updates();
                            }
                        }
                    }
                }
                if let Some(inner) = manager.as_mut() {
                    let _ = inner.stop_updates();
                }
            });
            Self { tx }
        }

        pub fn start(&self, slot: Arc<ObserverSlot>) -> Result<(), LocationError> {
            let (reply_tx, reply_rx) = mpsc::channel();
            self.tx
                .send(Command::Start {
                    slot,
                    reply: reply_tx,
                })
                .map_err(|_| LocationError::Unavailable("location worker stopped".into()))?;
            reply_rx
                .recv()
                .map_err(|_| LocationError::Unavailable("location worker stopped".into()))?
                .map_err(location_error)
        }

        pub fn stop(&self) {
            let _ = self.tx.send(Command::Stop);
        }
    }
}

// Linux allows Manager use from any thread, so the direct Mutex still holds.
#[cfg(target_os = "linux")]
struct Backend {
    manager: Mutex<Option<Manager>>,
}

#[cfg(target_os = "linux")]
impl Backend {
    fn new() -> Self {
        Self {
            manager: Mutex::new(None),
        }
    }

    fn start(&self, slot: Arc<ObserverSlot>) -> Result<(), LocationError> {
        let mut manager = lock(&self.manager);
        if manager.is_none() {
            let created = Manager::new(DesktopLocationHandler { slot }).map_err(location_error)?;
            *manager = Some(created);
        }
        let inner = manager
            .as_mut()
            .ok_or_else(|| location_error(robius_location::Error::PermanentlyUnavailable))?;
        inner
            .request_authorization(Access::Background, Accuracy::Precise)
            .map_err(location_error)?;
        inner.start_updates().map_err(location_error)
    }

    fn stop(&self) {
        let mut manager = lock(&self.manager);
        if let Some(inner) = manager.as_mut() {
            let _ = inner.stop_updates();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
