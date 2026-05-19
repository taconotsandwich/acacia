use crate::type_info::TypeInfo;

/// Runtime reflection trait for field-level introspection.
///
/// Types that implement `Reflect` can be queried at runtime for their
/// [`TypeInfo`] (static metadata) and provide read/write access to individual
/// fields by name.
///
/// In practice this trait will be derived via a proc-macro for user-facing
/// component structs, but it can also be implemented manually.
pub trait Reflect: 'static {
    /// Return the static type descriptor for this type.
    fn type_info() -> &'static TypeInfo
    where
        Self: Sized;

    /// Borrow a field by name as an opaque `&dyn Reflect`.
    ///
    /// Returns `None` if no field with the given name exists or if the field's
    /// type does not implement `Reflect`.
    fn field(&self, name: &str) -> Option<&dyn Reflect>;

    /// Mutably borrow a field by name as an opaque `&mut dyn Reflect`.
    ///
    /// Returns `None` if no field with the given name exists or if the field's
    /// type does not implement `Reflect`.
    fn field_mut(&mut self, name: &str) -> Option<&mut dyn Reflect>;

    /// The fully-qualified type name, identical to `std::any::type_name::<Self>()`.
    fn type_name(&self) -> &'static str;
}
