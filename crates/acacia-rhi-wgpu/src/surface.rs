use std::sync::{atomic::Ordering, Arc};

use acacia_rhi::{
    CompositeAlphaMode, Extent3d, MemoryIntent, PresentMode, RhiError, RhiResult,
    SharedSurfaceTarget, SurfaceCapabilities, SurfaceConfiguration, SurfaceDescriptor,
    SurfaceFrame, SurfaceFrameInfo, SurfaceHandle, SurfaceIssue, TextureDescriptor,
    TextureDimension,
};
use parking_lot::Mutex;

use crate::{
    device::{
        DeferredObject, DeferredResource, NativeSurface, NativeSurfaceFrame, NativeTexture,
        WgpuDevice,
    },
    formats::{rhi_texture_format, rhi_texture_usages, texture_format, texture_usages},
    lifecycle::remains_deferred,
};

pub(crate) struct OwnedSurface {
    pub(crate) surface: wgpu::Surface<'static>,
    _target: SharedSurfaceTarget,
}

impl OwnedSurface {
    pub(crate) fn new(instance: &wgpu::Instance, target: SharedSurfaceTarget) -> RhiResult<Self> {
        let display = target
            .get()
            .display_handle()
            .map_err(|error| surface_backend_error("display_handle", error))?
            .as_raw();
        let window = target
            .get()
            .window_handle()
            .map_err(|error| surface_backend_error("window_handle", error))?
            .as_raw();
        // The target is retained in `OwnedSurface` for at least as long as the
        // native surface, satisfying wgpu's raw-handle lifetime requirement.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(display),
                raw_window_handle: window,
            })
        }
        .map_err(|error| surface_backend_error("create_surface", error))?;
        Ok(Self {
            surface,
            _target: target,
        })
    }
}

impl WgpuDevice {
    pub(crate) fn create_surface_impl(
        &self,
        descriptor: SurfaceDescriptor,
    ) -> RhiResult<SurfaceHandle> {
        self.check_lost()?;
        let owned = OwnedSurface::new(&self.instance, descriptor.target)?;
        if !self.adapter.is_surface_supported(&owned.surface) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: "the selected adapter cannot present to this target".into(),
            });
        }
        Ok(self.surfaces.lock().insert(Arc::new(NativeSurface {
            owned,
            configuration: Mutex::new(None),
        })))
    }

    pub(crate) fn surface_capabilities_impl(
        &self,
        surface: SurfaceHandle,
    ) -> RhiResult<SurfaceCapabilities> {
        self.check_lost()?;
        let surface = self.surfaces.lock().get_cloned(surface)?;
        let capabilities = surface.owned.surface.get_capabilities(&self.adapter);
        Ok(SurfaceCapabilities {
            formats: capabilities
                .formats
                .into_iter()
                .filter_map(rhi_texture_format)
                .collect(),
            present_modes: capabilities
                .present_modes
                .into_iter()
                .filter_map(rhi_present_mode)
                .collect(),
            alpha_modes: capabilities
                .alpha_modes
                .into_iter()
                .map(rhi_alpha_mode)
                .collect(),
            usages: rhi_texture_usages(capabilities.usages),
            max_frame_latency: None,
        })
    }

    pub(crate) fn configure_surface_impl(
        &self,
        handle: SurfaceHandle,
        configuration: &SurfaceConfiguration,
    ) -> RhiResult<()> {
        self.check_lost()?;
        if configuration.width == 0 || configuration.height == 0 || configuration.usage.is_empty() {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: "width, height, and usage must be nonzero".into(),
            });
        }
        if configuration.desired_maximum_frame_latency == 0 {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: "desired maximum frame latency must be nonzero".into(),
            });
        }
        if self
            .surface_frames
            .lock()
            .any(|frame| frame.surface == handle)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: "cannot reconfigure a surface with an acquired frame".into(),
            });
        }
        let surface = self.surfaces.lock().get_cloned(handle)?;
        let capabilities = surface.owned.surface.get_capabilities(&self.adapter);
        let format = texture_format(configuration.format);
        let present_mode = present_mode(configuration.present_mode);
        let alpha_mode = alpha_mode(configuration.alpha_mode);
        let usages = texture_usages(configuration.usage);
        if configuration
            .view_formats
            .iter()
            .copied()
            .any(|view| texture_format(view).remove_srgb_suffix() != format.remove_srgb_suffix())
        {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: "view formats must be sRGB variants of the surface format".into(),
            });
        }
        if !capabilities.formats.contains(&format)
            || !capabilities.present_modes.contains(&present_mode)
            || !capabilities.alpha_modes.contains(&alpha_mode)
            || !capabilities.usages.contains(usages)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: "format, mode, alpha mode, or usage is unsupported".into(),
            });
        }
        let native = wgpu::SurfaceConfiguration {
            usage: usages,
            format,
            width: configuration.width,
            height: configuration.height,
            present_mode,
            desired_maximum_frame_latency: configuration.desired_maximum_frame_latency,
            alpha_mode,
            view_formats: configuration
                .view_formats
                .iter()
                .copied()
                .map(texture_format)
                .collect(),
        };
        surface.owned.surface.configure(&self.device, &native);
        *surface.configuration.lock() = Some(configuration.clone());
        Ok(())
    }

    pub(crate) fn acquire_surface_frame_impl(
        &self,
        surface_handle: SurfaceHandle,
    ) -> RhiResult<SurfaceFrame> {
        self.check_lost()?;
        if self
            .surface_frames
            .lock()
            .any(|frame| frame.surface == surface_handle)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: "the surface already has an acquired frame".into(),
            });
        }
        let surface = self.surfaces.lock().get_cloned(surface_handle)?;
        let configuration =
            surface
                .configuration
                .lock()
                .clone()
                .ok_or_else(|| RhiError::InvalidDescriptor {
                    object: "surface",
                    reason: "surface must be configured before frame acquisition".into(),
                })?;
        let (native_frame, suboptimal) =
            current_surface_texture(surface.owned.surface.get_current_texture())?;
        let texture = self.textures.lock().insert(NativeTexture {
            value: native_frame.texture.clone(),
            descriptor: Arc::new(TextureDescriptor {
                label: Some("surface frame".into()),
                size: Extent3d {
                    width: configuration.width,
                    height: configuration.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: configuration.format,
                usage: configuration.usage,
                memory: MemoryIntent::GpuOnly,
                view_formats: configuration.view_formats.clone(),
            }),
            surface_frame: None,
        });
        let token = self.surface_frames.lock().insert(NativeSurfaceFrame {
            surface: surface_handle,
            texture,
            value: native_frame,
        });
        self.textures.lock().get_mut(texture)?.surface_frame = Some(token);
        Ok(SurfaceFrame {
            surface: surface_handle,
            token,
            texture,
            info: SurfaceFrameInfo {
                width: configuration.width,
                height: configuration.height,
                format: configuration.format,
                suboptimal,
            },
        })
    }

    pub(crate) fn finish_surface_frame(&self, frame: SurfaceFrame, present: bool) -> RhiResult<()> {
        self.check_lost()?;
        let submissions = self.submissions.lock();
        {
            let frames = self.surface_frames.lock();
            let native = frames.get(frame.token)?;
            if native.surface != frame.surface || native.texture != frame.texture {
                return Err(RhiError::InvalidDescriptor {
                    object: "surface frame",
                    reason: "surface, token, and texture do not identify the same frame".into(),
                });
            }
        }
        let native = self.surface_frames.lock().remove(frame.token)?;
        let texture = self.textures.lock().remove(frame.texture)?;
        if texture.surface_frame != Some(frame.token) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface frame",
                reason: "transient texture ownership is inconsistent".into(),
            });
        }
        let retired_views = self
            .texture_views
            .lock()
            .remove_where(|view| view.texture == frame.texture);
        let retire_after = submissions.latest_submitted;
        let completed = self.completed_submission.load(Ordering::Acquire);
        if remains_deferred(retire_after, completed) {
            let mut deferred = self.deferred.lock();
            deferred.extend(retired_views.into_iter().map(|view| DeferredObject {
                retire_after,
                _resource: DeferredResource::TextureView(view),
            }));
            deferred.push(DeferredObject {
                retire_after,
                _resource: DeferredResource::Texture(texture),
            });
        }
        if present {
            native.value.present();
        }
        Ok(())
    }
}

fn present_mode(value: PresentMode) -> wgpu::PresentMode {
    match value {
        PresentMode::Fifo => wgpu::PresentMode::Fifo,
        PresentMode::FifoRelaxed => wgpu::PresentMode::FifoRelaxed,
        PresentMode::Mailbox => wgpu::PresentMode::Mailbox,
        PresentMode::Immediate => wgpu::PresentMode::Immediate,
    }
}

fn rhi_present_mode(value: wgpu::PresentMode) -> Option<PresentMode> {
    match value {
        wgpu::PresentMode::Fifo => Some(PresentMode::Fifo),
        wgpu::PresentMode::FifoRelaxed => Some(PresentMode::FifoRelaxed),
        wgpu::PresentMode::Mailbox => Some(PresentMode::Mailbox),
        wgpu::PresentMode::Immediate => Some(PresentMode::Immediate),
        wgpu::PresentMode::AutoVsync | wgpu::PresentMode::AutoNoVsync => None,
    }
}

fn alpha_mode(value: CompositeAlphaMode) -> wgpu::CompositeAlphaMode {
    match value {
        CompositeAlphaMode::Auto => wgpu::CompositeAlphaMode::Auto,
        CompositeAlphaMode::Opaque => wgpu::CompositeAlphaMode::Opaque,
        CompositeAlphaMode::Premultiplied => wgpu::CompositeAlphaMode::PreMultiplied,
        CompositeAlphaMode::PostMultiplied => wgpu::CompositeAlphaMode::PostMultiplied,
        CompositeAlphaMode::Inherit => wgpu::CompositeAlphaMode::Inherit,
    }
}

fn rhi_alpha_mode(value: wgpu::CompositeAlphaMode) -> CompositeAlphaMode {
    match value {
        wgpu::CompositeAlphaMode::Auto => CompositeAlphaMode::Auto,
        wgpu::CompositeAlphaMode::Opaque => CompositeAlphaMode::Opaque,
        wgpu::CompositeAlphaMode::PreMultiplied => CompositeAlphaMode::Premultiplied,
        wgpu::CompositeAlphaMode::PostMultiplied => CompositeAlphaMode::PostMultiplied,
        wgpu::CompositeAlphaMode::Inherit => CompositeAlphaMode::Inherit,
    }
}

fn current_surface_texture(
    result: wgpu::CurrentSurfaceTexture,
) -> RhiResult<(wgpu::SurfaceTexture, bool)> {
    match result {
        wgpu::CurrentSurfaceTexture::Success(texture) => Ok((texture, false)),
        wgpu::CurrentSurfaceTexture::Suboptimal(texture) => Ok((texture, true)),
        wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
            Err(RhiError::Surface(SurfaceIssue::Timeout))
        }
        wgpu::CurrentSurfaceTexture::Outdated => Err(RhiError::Surface(SurfaceIssue::Outdated)),
        wgpu::CurrentSurfaceTexture::Lost => Err(RhiError::Surface(SurfaceIssue::Lost)),
        wgpu::CurrentSurfaceTexture::Validation => Err(RhiError::Backend {
            backend: acacia_rhi::BackendId::WGPU,
            code: "surface_validation".into(),
            message: "surface acquisition failed validation".into(),
        }),
    }
}

fn surface_backend_error(code: &'static str, error: impl std::fmt::Display) -> RhiError {
    RhiError::Backend {
        backend: acacia_rhi::BackendId::WGPU,
        code: code.into(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{ObjectKind, SurfaceFrameHandle};

    use crate::table::Table;

    #[test]
    fn surface_frame_token_is_move_only_at_the_table_boundary() {
        let mut frames = Table::new(ObjectKind::Surface, 12);
        let token: SurfaceFrameHandle = frames.insert(());
        frames.remove(token).expect("the acquired token is live");
        assert!(frames.remove(token).is_err());
    }
}
