use super::{PluginExport, PluginInfo};

// `_` infers only when exactly one impl applies, so each probe compiles only
// while the type lacks the auto trait. A raw-pointer descriptor that regains an
// `unsafe impl Send` or `Sync` stops this module from compiling.
trait AmbiguousIfSend<A> {
    fn probe() {}
}
impl<T: ?Sized> AmbiguousIfSend<()> for T {}
impl<T: ?Sized + Send> AmbiguousIfSend<u8> for T {}

trait AmbiguousIfSync<A> {
    fn probe() {}
}
impl<T: ?Sized> AmbiguousIfSync<()> for T {}
impl<T: ?Sized + Sync> AmbiguousIfSync<u8> for T {}

#[test]
fn plugin_descriptors_take_their_auto_traits_from_raw_pointer_fields() {
    <PluginInfo as AmbiguousIfSend<_>>::probe();
    <PluginInfo as AmbiguousIfSync<_>>::probe();
    <PluginExport as AmbiguousIfSend<_>>::probe();
    <PluginExport as AmbiguousIfSync<_>>::probe();
}
