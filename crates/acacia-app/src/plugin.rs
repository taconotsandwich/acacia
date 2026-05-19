use crate::app::App;

/// A modular unit of engine functionality.
pub trait Plugin: 'static {
    fn build(&self, app: &mut App);
}

/// A collection of plugins that can be added together.
pub trait PluginGroup {
    fn build(self, app: &mut App);
}
