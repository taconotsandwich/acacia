pub mod evidence;
#[cfg(feature = "input")]
pub mod input;
pub mod worker;

pub mod managed;
pub use managed::discover as discover_managed;
pub use managed::parse_discovery as parse_managed_discovery;
mod session;
pub use session::TestSession;

pub trait Host {
    fn step(&mut self) -> Result<(), String>;
    fn clock(&self) -> (u64, u64);
    fn shutdown(&mut self) -> Result<(), String>;
    fn is_active(&self) -> bool;
    fn capture_logs(&mut self);
    fn queue_input(&mut self, command: &acacia_test::TestCommand) -> Result<(), String>;
    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, String>;
}
