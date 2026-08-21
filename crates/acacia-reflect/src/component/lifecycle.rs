use alloc::sync::Arc;
use core::alloc::Layout;

// ---------------------------------------------------------------------------
// Component glue
// ---------------------------------------------------------------------------

/// Drop glue for one component representation.
///
/// The glue receives the bytes of exactly one live value of the layout it was
/// built for and drops that value in place without freeing the storage.
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct DropFn {
    layout: Layout,
    glue: Arc<dyn Fn(&mut [u8]) + Send + Sync>,
}

impl DropFn {
    /// Build drop glue for values of `layout`.
    ///
    /// This is safe to call with any closure: [`DropFn::call`] hands the glue
    /// bytes its caller has already declared dead, so glue that does nothing
    /// leaks the value and glue that writes to the bytes writes to a value
    /// that is never used again.
    pub fn new(layout: Layout, glue: impl Fn(&mut [u8]) + Send + Sync + 'static) -> Self {
        Self {
            layout,
            glue: Arc::new(glue),
        }
    }

    /// The layout of the values this glue drops.
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Drop the value stored in `bytes` in place.
    ///
    /// # Panics
    ///
    /// Panics if `bytes.len()` differs from the layout size or `bytes` is not
    /// aligned for the layout.
    pub fn call(&self, bytes: &mut [u8]) {
        assert_eq!(
            bytes.len(),
            self.layout.size(),
            "drop glue received a byte length that does not match its layout"
        );
        assert!(
            bytes.as_ptr().addr().is_multiple_of(self.layout.align()),
            "drop glue received misaligned bytes"
        );
        (self.glue)(bytes);
    }
}

/// Clone glue for one component representation.
///
/// The glue reads exactly one live value from its source and writes exactly
/// one fully initialized, independently owned clone into its destination.
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct CloneFn {
    layout: Layout,
    glue: Arc<dyn Fn(&[u8], &mut [u8]) + Send + Sync>,
}

impl CloneFn {
    /// Build clone glue for values of `layout`.
    ///
    /// The glue must write every destination byte it means to keep. The
    /// destination is caller-owned, zero-filled storage, and the glue may read
    /// those zeros.
    pub fn new(layout: Layout, glue: impl Fn(&[u8], &mut [u8]) + Send + Sync + 'static) -> Self {
        Self {
            layout,
            glue: Arc::new(glue),
        }
    }

    /// The layout of the values this glue clones.
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Clone the value stored in `source` into `destination`.
    ///
    /// # Panics
    ///
    /// Panics if either length differs from the layout size or either slice is
    /// not aligned for the layout.
    pub fn call(&self, source: &[u8], destination: &mut [u8]) {
        let size = self.layout.size();
        let align = self.layout.align();
        assert_eq!(
            source.len(),
            size,
            "clone glue received a source length that does not match its layout"
        );
        assert_eq!(
            destination.len(),
            size,
            "clone glue received a destination length that does not match its layout"
        );
        assert!(
            source.as_ptr().addr().is_multiple_of(align),
            "clone glue received a misaligned source"
        );
        assert!(
            destination.as_ptr().addr().is_multiple_of(align),
            "clone glue received a misaligned destination"
        );
        (self.glue)(source, destination);
    }
}
