use super::{ExportEntry, LibManifest};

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
fn manifest_descriptors_take_their_auto_traits_from_raw_pointer_fields() {
    <LibManifest as AmbiguousIfSend<_>>::probe();
    <LibManifest as AmbiguousIfSync<_>>::probe();
    <ExportEntry as AmbiguousIfSend<_>>::probe();
    <ExportEntry as AmbiguousIfSync<_>>::probe();
}

#[cfg(feature = "native-importer")]
#[test]
fn native_importer_descriptors_take_their_auto_traits_from_raw_pointer_fields() {
    use crate::native_importer::{NativeBytes, NativeImporterDeclaration, NativeImporterManifest};

    <NativeBytes as AmbiguousIfSend<_>>::probe();
    <NativeBytes as AmbiguousIfSync<_>>::probe();
    <NativeImporterDeclaration as AmbiguousIfSend<_>>::probe();
    <NativeImporterDeclaration as AmbiguousIfSync<_>>::probe();
    <NativeImporterManifest as AmbiguousIfSend<_>>::probe();
    <NativeImporterManifest as AmbiguousIfSync<_>>::probe();
}
