use crate::request_lifecycle::{
    REQUEST_LIFECYCLE_EVENT, RequestLifecycleEvent, RequestLifecycleSink,
};
use tauri::{AppHandle, Emitter};

pub struct TauriRequestLifecycleSink {
    app: AppHandle,
}

impl TauriRequestLifecycleSink {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl RequestLifecycleSink for TauriRequestLifecycleSink {
    fn publish(&self, event: &RequestLifecycleEvent) {
        let _ = self.app.emit(REQUEST_LIFECYCLE_EVENT, event);
    }
}
