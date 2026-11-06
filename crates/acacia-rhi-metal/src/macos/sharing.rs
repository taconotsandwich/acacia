//! Textures whose memory another process maps: Metal textures on IOSurfaces, handed between
//! processes as Mach send rights.
//!
//! The exporter creates the IOSurface and a send right to it; the importer looks the surface up
//! from that right. Each process orders its own use of the texture; Metal needs no transfer of
//! ownership between them.

use std::{ffi::c_void, sync::Arc};

use acacia_rhi::{
    AddressSpace, MachSendRight, RhiError, RhiResult, SharedMemoryHandle, SharedTextureMemory,
    TextureAspect, TextureDescriptor, TextureHandle, validate_shared_texture_descriptor,
    validation::validate_texture_descriptor,
};
use objc2::{Encoding, RefEncode, msg_send, rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{MTLDevice, MTLResource, MTLStorageMode, MTLTexture, MTLTextureDescriptor};

use super::{
    device::MetalDevice,
    formats::metal_pixel_format,
    resource_validation::{texture_type, texture_usage},
    resources::NativeTexture,
};

const LAYOUT_TAG: [u8; 4] = *b"AMT1";
const LAYOUT_LEN: usize = 26;

/// What the importing device checks before it maps an exported surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ExportedLayout {
    pub registry_id: u64,
    pub width: u32,
    pub height: u32,
    pub format: u16,
    pub usage: u32,
}

impl ExportedLayout {
    fn of(registry_id: u64, descriptor: &TextureDescriptor) -> Self {
        Self {
            registry_id,
            width: descriptor.size.width,
            height: descriptor.size.height,
            format: descriptor.format.stable_code(),
            usage: descriptor.usage.bits(),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(LAYOUT_LEN);
        bytes.extend_from_slice(&LAYOUT_TAG);
        bytes.extend_from_slice(&self.registry_id.to_le_bytes());
        bytes.extend_from_slice(&self.width.to_le_bytes());
        bytes.extend_from_slice(&self.height.to_le_bytes());
        bytes.extend_from_slice(&self.format.to_le_bytes());
        bytes.extend_from_slice(&self.usage.to_le_bytes());
        bytes
    }

    pub fn decode(bytes: &[u8]) -> RhiResult<Self> {
        let refused = || invalid("the shared memory layout was not exported by a Metal device");
        if bytes.len() != LAYOUT_LEN || bytes[..4] != LAYOUT_TAG {
            return Err(refused());
        }
        let field = |range: std::ops::Range<usize>| &bytes[range];
        Ok(Self {
            registry_id: u64::from_le_bytes(field(4..12).try_into().map_err(|_| refused())?),
            width: u32::from_le_bytes(field(12..16).try_into().map_err(|_| refused())?),
            height: u32::from_le_bytes(field(16..20).try_into().map_err(|_| refused())?),
            format: u16::from_le_bytes(field(20..22).try_into().map_err(|_| refused())?),
            usage: u32::from_le_bytes(field(22..26).try_into().map_err(|_| refused())?),
        })
    }

    /// Checks that a device with `registry_id` can show the surface as `descriptor`.
    pub fn check(&self, registry_id: u64, descriptor: &TextureDescriptor) -> RhiResult<()> {
        if self.registry_id != registry_id {
            return Err(RhiError::Unsupported {
                operation: "shared textures from another device",
            });
        }
        if *self != Self::of(registry_id, descriptor) {
            return Err(invalid(
                "the descriptor differs from the one the memory was exported with",
            ));
        }
        Ok(())
    }
}

fn invalid(reason: &str) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "shared texture",
        reason: reason.to_string(),
    }
}

#[repr(C)]
struct IOSurfaceOpaque {
    _private: [u8; 0],
}

// SAFETY: IOSurfaceRef is a pointer to the opaque `__IOSurface` struct, which is how Metal's
// `newTextureWithDescriptor:iosurface:plane:` declares its argument.
unsafe impl RefEncode for IOSurfaceOpaque {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__IOSurface", &[]));
}

type IOSurfaceRef = *mut IOSurfaceOpaque;
type CFTypeRef = *const c_void;

#[repr(C)]
struct CFDictionaryCallBacks {
    _private: [u8; 0],
}

const CF_NUMBER_SINT64_TYPE: isize = 4;

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    static kIOSurfaceWidth: CFTypeRef;
    static kIOSurfaceHeight: CFTypeRef;
    static kIOSurfaceBytesPerElement: CFTypeRef;
    static kIOSurfaceBytesPerRow: CFTypeRef;
    fn IOSurfaceCreate(properties: CFTypeRef) -> IOSurfaceRef;
    fn IOSurfaceCreateMachPort(buffer: IOSurfaceRef) -> u32;
    fn IOSurfaceLookupFromMachPort(port: u32) -> IOSurfaceRef;
    fn IOSurfaceGetWidth(buffer: IOSurfaceRef) -> usize;
    fn IOSurfaceGetHeight(buffer: IOSurfaceRef) -> usize;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: CFDictionaryCallBacks;
    static kCFTypeDictionaryValueCallBacks: CFDictionaryCallBacks;
    fn CFNumberCreate(allocator: CFTypeRef, the_type: isize, value: *const c_void) -> CFTypeRef;
    fn CFDictionaryCreate(
        allocator: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const CFDictionaryCallBacks,
        value_callbacks: *const CFDictionaryCallBacks,
    ) -> CFTypeRef;
    fn CFRelease(object: CFTypeRef);
}

/// One reference to a Core Foundation object, released when dropped.
struct Owned(CFTypeRef);

impl Owned {
    fn new(object: CFTypeRef) -> Option<Self> {
        (!object.is_null()).then_some(Self(object))
    }

    fn number(value: i64) -> Option<Self> {
        // SAFETY: CFNumberCreate reads one i64 from a live local and returns a new reference or
        // null.
        Self::new(unsafe {
            CFNumberCreate(
                std::ptr::null(),
                CF_NUMBER_SINT64_TYPE,
                std::ptr::from_ref(&value).cast(),
            )
        })
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the value owns one reference to the object.
        unsafe { CFRelease(self.0) };
    }
}

/// One reference to an IOSurface, released when dropped.
struct Surface(IOSurfaceRef);

impl Surface {
    fn create(width: u32, height: u32, bytes_per_element: u32, bytes_per_row: u64) -> Option<Self> {
        let values = [
            Owned::number(i64::from(width))?,
            Owned::number(i64::from(height))?,
            Owned::number(i64::from(bytes_per_element))?,
            Owned::number(i64::try_from(bytes_per_row).ok()?)?,
        ];
        let values = values.each_ref().map(|value| value.0);
        // SAFETY: the keys are IOSurface's own property keys and the values live numbers; the
        // dictionary retains both.
        let properties = Owned::new(unsafe {
            let keys = [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfaceBytesPerRow,
            ];
            CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                keys.len() as isize,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            )
        })?;
        // SAFETY: the properties are a live dictionary; the call returns a new reference or null.
        let surface = unsafe { IOSurfaceCreate(properties.0) };
        (!surface.is_null()).then_some(Self(surface))
    }

    fn lookup(port: &MachSendRight) -> Option<Self> {
        // SAFETY: the send right is alive for the call; the lookup returns a new reference or
        // null and leaves the right with the caller.
        let surface = unsafe { IOSurfaceLookupFromMachPort(port.as_raw()) };
        (!surface.is_null()).then_some(Self(surface))
    }

    fn mach_port(&self) -> Option<MachSendRight> {
        // SAFETY: the surface is alive; the call returns a new send right this task owns, or
        // MACH_PORT_NULL.
        let port = unsafe { IOSurfaceCreateMachPort(self.0) };
        // SAFETY: a non-null name is a send right whose one reference the caller now holds.
        (port != 0).then(|| unsafe { MachSendRight::from_raw(port) })
    }

    fn size(&self) -> (usize, usize) {
        // SAFETY: the surface is alive.
        unsafe { (IOSurfaceGetWidth(self.0), IOSurfaceGetHeight(self.0)) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the value owns one reference to the surface.
        unsafe { CFRelease(self.0.cast_const().cast()) };
    }
}

impl MetalDevice {
    pub(crate) fn create_shared_texture_impl(
        &self,
        descriptor: &TextureDescriptor,
    ) -> RhiResult<(TextureHandle, SharedTextureMemory)> {
        validate_texture_descriptor(descriptor, &self.info.capabilities)?;
        validate_shared_texture_descriptor(descriptor)?;
        let format = metal_pixel_format(descriptor.format);
        let bytes_per_element = descriptor
            .format
            .block_copy_size(TextureAspect::All)
            .ok_or_else(|| invalid("the format has no single texel size"))?;
        let alignment = self
            .native
            .minimumLinearTextureAlignmentForPixelFormat(format)
            .max(1) as u64;
        let bytes_per_row = (u64::from(descriptor.size.width) * u64::from(bytes_per_element))
            .div_ceil(alignment)
            * alignment;
        let surface = Surface::create(
            descriptor.size.width,
            descriptor.size.height,
            bytes_per_element,
            bytes_per_row,
        )
        .ok_or_else(|| RhiError::ResourceExhausted {
            reason: format!(
                "IOSurface could not allocate a {}x{} surface",
                descriptor.size.width, descriptor.size.height
            ),
        })?;
        let port = surface.mach_port().ok_or(RhiError::Unsupported {
            operation: "handing an IOSurface to another process",
        })?;
        let value = self.texture_on_surface(descriptor, &surface)?;
        let layout = ExportedLayout::of(self.native.registryID(), descriptor).encode();
        let handle = self.insert_shared_texture(descriptor, value);
        Ok((
            handle,
            SharedTextureMemory {
                layout,
                handle: SharedMemoryHandle::MachPort(port),
            },
        ))
    }

    pub(crate) fn import_shared_texture_impl(
        &self,
        descriptor: &TextureDescriptor,
        memory: SharedTextureMemory,
    ) -> RhiResult<TextureHandle> {
        validate_texture_descriptor(descriptor, &self.info.capabilities)?;
        validate_shared_texture_descriptor(descriptor)?;
        ExportedLayout::decode(&memory.layout)?.check(self.native.registryID(), descriptor)?;
        let port = memory
            .handle
            .into_mach_port()
            .map_err(|_| invalid("a Metal device imports shared memory only as a Mach port"))?;
        let surface =
            Surface::lookup(&port).ok_or_else(|| invalid("the Mach port names no IOSurface"))?;
        drop(port);
        let size = (
            descriptor.size.width as usize,
            descriptor.size.height as usize,
        );
        if surface.size() != size {
            return Err(invalid("the IOSurface differs in size from the descriptor"));
        }
        let value = self.texture_on_surface(descriptor, &surface)?;
        Ok(self.insert_shared_texture(descriptor, value))
    }

    fn texture_on_surface(
        &self,
        descriptor: &TextureDescriptor,
        surface: &Surface,
    ) -> RhiResult<Retained<ProtocolObject<dyn MTLTexture>>> {
        let native = MTLTextureDescriptor::new();
        native.setPixelFormat(metal_pixel_format(descriptor.format));
        native.setTextureType(texture_type(descriptor));
        // SAFETY: the extent passed shared validation and fits the surface it views.
        unsafe {
            native.setWidth(descriptor.size.width as usize);
            native.setHeight(descriptor.size.height as usize);
        }
        // A surface lives in memory the CPU can reach; a GPU with memory of its own caches it.
        native.setStorageMode(match self.info.address_space.value().copied() {
            Some(AddressSpace::Separate) => MTLStorageMode::Managed,
            _ => MTLStorageMode::Shared,
        });
        native.setUsage(texture_usage(descriptor));
        // SAFETY: the descriptor describes one 2D plane matching the surface, and the texture
        // retains the surface for as long as it lives.
        let value: Option<Retained<ProtocolObject<dyn MTLTexture>>> = unsafe {
            msg_send![
                &*self.native,
                newTextureWithDescriptor: &*native,
                iosurface: surface.0,
                plane: 0usize
            ]
        };
        let value = value.ok_or(RhiError::Unsupported {
            operation: "shared textures of this format and usage",
        })?;
        if let Some(label) = descriptor.label.as_deref() {
            value.setLabel(Some(&NSString::from_str(label)));
        }
        Ok(value)
    }

    fn insert_shared_texture(
        &self,
        descriptor: &TextureDescriptor,
        value: Retained<ProtocolObject<dyn MTLTexture>>,
    ) -> TextureHandle {
        self.textures.lock().insert(NativeTexture {
            value,
            descriptor: Arc::new(descriptor.clone()),
            surface_frame: None,
        })
    }
}

#[cfg(test)]
#[path = "../tests/macos/sharing/mod.rs"]
mod tests;
