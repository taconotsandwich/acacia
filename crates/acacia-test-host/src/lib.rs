#[cfg(all(feature = "player", not(target_arch = "wasm32")))]
mod player;
#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub mod web;
#[cfg(all(feature = "player", not(target_arch = "wasm32")))]
pub use player::{run_packaged_player, run_packaged_player_tcp};
pub mod evidence;
#[cfg(feature = "input")]
pub mod input;
#[cfg(feature = "rendering")]
pub mod rendering;
#[cfg(feature = "application")]
pub mod runtime_host;
#[cfg(feature = "ui")]
pub mod ui;
#[cfg(feature = "window")]
mod windows;
pub mod worker;

pub mod managed;
pub use managed::discover as discover_managed;
pub use managed::parse_discovery as parse_managed_discovery;
mod session;
pub use session::{shutdown, TestSession};

pub type CaptureFuture<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<image::RgbaImage, acacia_test::TestFailure>> + 'a>,
>;

pub trait Host {
    fn capture_frame(&mut self) -> CaptureFuture<'_>;
    fn execute_ui(
        &mut self,
        aliases: &std::collections::BTreeMap<String, acacia_script_rs::NodeRef>,
        target: &acacia_test::UiTestTarget,
        action: acacia_test::UiTestAction,
    ) -> Result<(), acacia_test::TestFailure>;
    fn step(&mut self) -> Result<(), String>;
    fn clock(&self) -> (u64, u64);
    fn shutdown(&mut self) -> Result<(), String>;
    fn is_active(&self) -> bool;
    fn capture_logs(&mut self);
    fn queue_input(
        &mut self,
        command: &acacia_test::TestCommand,
    ) -> Result<(), acacia_test::TestFailure>;
    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, String>;
}
