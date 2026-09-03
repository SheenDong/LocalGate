#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleAction {
    HideWindow,
    ShutdownRouter,
}

#[derive(Debug, Default)]
pub struct LifecycleController {
    router_running: bool,
}

impl LifecycleController {
    pub fn set_router_running(&mut self, running: bool) {
        self.router_running = running;
    }
    pub fn router_running(&self) -> bool {
        self.router_running
    }
    pub fn on_window_close(&self) -> LifecycleAction {
        LifecycleAction::HideWindow
    }
    pub fn on_quit(&mut self) -> LifecycleAction {
        self.router_running = false;
        LifecycleAction::ShutdownRouter
    }
}

#[cfg(test)]
mod tests {
    use super::{LifecycleAction, LifecycleController};

    #[test]
    fn window_close_hides_but_explicit_quit_stops_router() {
        let mut lifecycle = LifecycleController::default();
        lifecycle.set_router_running(true);
        assert_eq!(lifecycle.on_window_close(), LifecycleAction::HideWindow);
        assert!(lifecycle.router_running());
        assert_eq!(lifecycle.on_quit(), LifecycleAction::ShutdownRouter);
        assert!(!lifecycle.router_running());
    }
}
