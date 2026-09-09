pub mod evidence;
pub mod worker;

pub mod managed;
pub use managed::discover as discover_managed;
pub use managed::parse_discovery as parse_managed_discovery;

pub trait Host {
    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, String>;
}
