//! Textures whose memory another process maps.
//!
//! One device creates a shared texture and exports its memory; a device in another process
//! imports that memory and draws into or samples the same pixels. Only the memory crosses:
//! each process orders its own use of the texture, so no fence, semaphore or event is shared.

use crate::{DescriptorValidationError, MemoryIntent, RhiError, RhiResult, TextureDescriptor, TextureDimension};

/// The memory of one shared texture, as its creator exported it.
///
/// `layout` holds the facts the importing device checks before it maps the memory: which device
/// and driver made it, how large it is and how its pixels are laid out. Its encoding belongs to
/// the backend; callers carry it unchanged.
#[derive(Debug)]
pub struct SharedTextureMemory {
    pub layout: Vec<u8>,
    pub handle: SharedMemoryHandle,
}

impl SharedTextureMemory {
    /// A second handle to the same memory, with its own layout copy, so the memory can be handed
    /// to one more importer while this one is kept.
    pub fn try_clone(&self) -> std::io::Result<Self> {
        Ok(Self {
            layout: self.layout.clone(),
            handle: self.handle.try_clone()?,
        })
    }
}

/// The process-transferable handle of a shared texture's memory.
#[derive(Debug)]
pub enum SharedMemoryHandle {
    /// A file descriptor, passed between processes as `SCM_RIGHTS` ancillary data.
    #[cfg(unix)]
    Fd(std::os::fd::OwnedFd),
    /// A Mach send right, passed between processes in a Mach message.
    #[cfg(target_os = "macos")]
    MachPort(MachSendRight),
}

impl SharedMemoryHandle {
    /// A second handle to the same memory, released on its own.
    pub fn try_clone(&self) -> std::io::Result<Self> {
        match self {
            #[cfg(unix)]
            Self::Fd(fd) => fd.try_clone().map(Self::Fd),
            #[cfg(target_os = "macos")]
            Self::MachPort(port) => port.try_clone().map(Self::MachPort),
            #[cfg(not(unix))]
            _ => unreachable!("this platform has no shared memory handle"),
        }
    }

    /// The file descriptor this handle holds, or the handle itself when it holds another kind.
    #[cfg(unix)]
    pub fn into_fd(self) -> Result<std::os::fd::OwnedFd, Self> {
        match self {
            Self::Fd(fd) => Ok(fd),
            #[cfg(target_os = "macos")]
            other => Err(other),
        }
    }

    /// The Mach send right this handle holds, or the handle itself when it holds another kind.
    #[cfg(target_os = "macos")]
    pub fn into_mach_port(self) -> Result<MachSendRight, Self> {
        match self {
            Self::MachPort(port) => Ok(port),
            other => Err(other),
        }
    }
}

/// One send right of this task, released when dropped.
#[cfg(target_os = "macos")]
#[derive(Debug)]
pub struct MachSendRight(u32);

#[cfg(target_os = "macos")]
impl MachSendRight {
    /// Takes ownership of one user reference to the send right `name`.
    ///
    /// # Safety
    ///
    /// `name` must be a send right of this task, and the caller must hold the reference it hands
    /// over: nothing else may release it.
    #[must_use]
    pub unsafe fn from_raw(name: u32) -> Self {
        Self(name)
    }

    #[must_use]
    pub fn as_raw(&self) -> u32 {
        self.0
    }

    /// One more user reference to the same send right, released on its own.
    pub fn try_clone(&self) -> std::io::Result<Self> {
        // SAFETY: the value names a send right of this task, and `mach_task_self_` is
        // initialised by libSystem before any Rust code runs.
        let status = unsafe { mach_port_mod_refs(mach_task_self_, self.0, MACH_PORT_RIGHT_SEND, 1) };
        if status != 0 {
            return Err(std::io::Error::other(format!(
                "mach_port_mod_refs failed with kern_return_t {status}"
            )));
        }
        Ok(Self(self.0))
    }

    /// Gives up ownership without releasing the right, for a message that moves it.
    #[must_use]
    pub fn into_raw(self) -> u32 {
        let name = self.0;
        std::mem::forget(self);
        name
    }
}

#[cfg(target_os = "macos")]
const MACH_PORT_RIGHT_SEND: u32 = 0;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    static mach_task_self_: u32;
    fn mach_port_deallocate(task: u32, name: u32) -> i32;
    fn mach_port_mod_refs(task: u32, name: u32, right: u32, delta: i32) -> i32;
}

#[cfg(target_os = "macos")]
impl Drop for MachSendRight {
    fn drop(&mut self) {
        // SAFETY: the value owns one user reference to this send right in this task, and
        // `mach_task_self_` is initialised by libSystem before any Rust code runs.
        unsafe {
            mach_port_deallocate(mach_task_self_, self.0);
        }
    }
}

/// Checks the descriptor of a shared texture: one 2D image in an uncompressed colour format,
/// of one mip level, one layer and one sample, viewed only in its own format and kept in memory
/// that outlives a pass.
pub fn validate_shared_texture_descriptor(descriptor: &TextureDescriptor) -> RhiResult<()> {
    let reason = if descriptor.dimension != TextureDimension::D2 {
        Some(DescriptorValidationError::SharedTextureMustBe2d {
            dimension: descriptor.dimension,
        })
    } else if descriptor.size.depth_or_array_layers != 1 {
        Some(DescriptorValidationError::SharedTextureMustBeSingleLayer {
            layers: descriptor.size.depth_or_array_layers,
        })
    } else if descriptor.mip_level_count != 1 {
        Some(DescriptorValidationError::SharedTextureMustBeSingleMip {
            mip_level_count: descriptor.mip_level_count,
        })
    } else if descriptor.sample_count != 1 {
        Some(DescriptorValidationError::SharedTextureMustBeSingleSample {
            sample_count: descriptor.sample_count,
        })
    } else if descriptor.format.is_depth_stencil() || descriptor.format.is_compressed() {
        Some(DescriptorValidationError::SharedTextureFormatUnsupported {
            format: descriptor.format,
        })
    } else if !descriptor.view_formats.is_empty() {
        Some(DescriptorValidationError::SharedTextureViewFormatsNotAllowed)
    } else if descriptor.memory == MemoryIntent::TransientAttachment {
        Some(DescriptorValidationError::SharedTextureCannotBeTransient)
    } else {
        None
    };
    match reason {
        Some(reason) => Err(RhiError::InvalidDescriptor {
            object: "shared texture",
            reason,
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "tests/sharing/mod.rs"]
mod tests;
