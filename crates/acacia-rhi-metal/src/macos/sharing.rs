//! Textures whose memory another process maps: Metal textures on IOSurfaces, handed between
//! processes as Mach send rights.
//!
//! The exporter creates the IOSurface and a send right to it; the importer looks the surface up
//! from that right. Each process orders its own use of the texture; Metal needs no transfer of
//! ownership between them.

use std::sync::Arc;

use acacia_rhi::{
    AddressSpace, MachSendRight, RhiError, RhiResult, SharedMemoryHandle, SharedTextureMemory,
    TextureAspect, TextureDescriptor, TextureHandle, validate_shared_texture_descriptor,
    validation::validate_texture_descriptor,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained};
use objc2_foundation::NSString;
use objc2_io_surface::{
    IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceBytesPerRow, kIOSurfaceHeight,
    kIOSurfaceWidth,
};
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

/// A new IOSurface of one plane with the given layout, or None when IOSurface refuses it.
fn create_surface(
    width: u32,
    height: u32,
    bytes_per_element: u32,
    bytes_per_row: u64,
) -> Option<CFRetained<IOSurfaceRef>> {
    let values = [
        CFNumber::new_i64(i64::from(width)),
        CFNumber::new_i64(i64::from(height)),
        CFNumber::new_i64(i64::from(bytes_per_element)),
        CFNumber::new_i64(i64::try_from(bytes_per_row).ok()?),
    ];
    // SAFETY: the keys are IOSurface's own constant strings, which the framework defines before
    // any code of this process runs and never writes.
    let keys = unsafe {
        [
            kIOSurfaceWidth,
            kIOSurfaceHeight,
            kIOSurfaceBytesPerElement,
            kIOSurfaceBytesPerRow,
        ]
    };
    let properties = CFDictionary::from_slices(&keys, &values.each_ref().map(|value| &**value));
    // SAFETY: every key is an IOSurface property key, and every value the CFNumber that key takes.
    unsafe { IOSurfaceRef::new(properties.as_ref()) }
}

/// A new send right to `surface`, or None when IOSurface gives none.
fn mach_port(surface: &IOSurfaceRef) -> Option<MachSendRight> {
    let port = surface.create_mach_port();
    // SAFETY: a non-null name is a new send right whose one reference the caller now holds.
    (port != 0).then(|| unsafe { MachSendRight::from_raw(port) })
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
        let surface = create_surface(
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
        let port = mach_port(&surface).ok_or(RhiError::Unsupported {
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
        let surface = IOSurfaceRef::lookup_from_mach_port(port.as_raw())
            .ok_or_else(|| invalid("the Mach port names no IOSurface"))?;
        drop(port);
        let size = (
            descriptor.size.width as usize,
            descriptor.size.height as usize,
        );
        if (surface.width(), surface.height()) != size {
            return Err(invalid("the IOSurface differs in size from the descriptor"));
        }
        let value = self.texture_on_surface(descriptor, &surface)?;
        Ok(self.insert_shared_texture(descriptor, value))
    }

    fn texture_on_surface(
        &self,
        descriptor: &TextureDescriptor,
        surface: &IOSurfaceRef,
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
        // The texture retains the surface for as long as it lives.
        let value = self
            .native
            .newTextureWithDescriptor_iosurface_plane(&native, surface, 0)
            .ok_or(RhiError::Unsupported {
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
