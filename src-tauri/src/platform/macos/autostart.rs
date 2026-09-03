#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutostartState {
    pub enabled: bool,
}

impl Default for AutostartState {
    fn default() -> Self {
        Self { enabled: false }
    }
}
