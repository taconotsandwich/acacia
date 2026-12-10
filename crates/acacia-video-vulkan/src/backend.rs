//! Registering Vulkan AV1 decode with Acacia's backend registry.

use std::sync::Arc;

use acacia_gpu::GpuDevice;
use acacia_rhi_ash::VulkanInterop;
use acacia_video::decode::registry::{BackendId, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported};
use acacia_video::decode::{VideoDecoder, VideoError};
use acacia_video::{VideoCodec, VideoContainer, VideoSource};

use crate::decoder::VulkanDecoder;
#[cfg(test)]
use crate::probe::{DpbLayout, Readback};
use crate::probe::{ProbeSupport, probe_vulkan};

/// AV1 hardware decoding on the Vulkan device already used by the renderer.
///
/// Constructing the backend performs the device-side capability probe once.
/// Media-specific checks remain in [`DecodeBackend::probe`], while opening a
/// source reuses the recorded device result before creating a demuxer or any
/// Vulkan object.
pub struct VulkanBackend {
    gpu: GpuDevice,
    interop: Option<VulkanInterop>,
    support: Result<ProbeSupport, Unsupported>,
}

impl VulkanBackend {
    /// Builds a backend for `device` without creating a second Vulkan device.
    ///
    /// A non-Vulkan renderer is a valid input. Its later probe result declines
    /// with [`Unsupported::NoDeviceSupport`] rather than panicking.
    pub fn new(device: &GpuDevice) -> Self {
        let interop = device.vulkan_interop();
        let support = probe_vulkan(interop.as_ref());
        Self {
            gpu: device.clone(),
            interop,
            support,
        }
    }

    fn device_support(&self) -> Result<&ProbeSupport, Unsupported> {
        self.support.as_ref().map_err(Clone::clone)
    }

    #[cfg(test)]
    pub(crate) fn selected_dpb_layout(&self) -> Option<DpbLayout> {
        self.support.as_ref().ok().map(|support| support.dpb_layout)
    }

    #[cfg(test)]
    pub(crate) fn selected_readback(&self) -> Option<Readback> {
        self.support.as_ref().ok().map(|support| support.readback)
    }
}

impl DecodeBackend for VulkanBackend {
    fn id(&self) -> BackendId {
        BackendId::Vulkan
    }

    fn probe(&self, request: &DecodeRequest) -> Result<(), Unsupported> {
        if request.codec != VideoCodec::Av1 {
            return Err(Unsupported::Codec(request.codec.clone()));
        }
        if !demuxable(&request.container) {
            return Err(Unsupported::Container(request.container.clone()));
        }
        if let Some(audio) = &request.audio
            && !audio.is_playable()
        {
            return Err(Unsupported::AudioCodec(audio.clone()));
        }

        let support = self.device_support()?;
        let minimum = support.capabilities.min_coded_extent;
        if (request.width != 0 && request.width < minimum.width)
            || (request.height != 0 && request.height < minimum.height)
        {
            return Err(Unsupported::NoDeviceSupport(format!(
                "requested coded extent {}x{} is below the device minCodedExtent {}x{}; zero dimensions are treated as unknown",
                request.width, request.height, minimum.width, minimum.height
            )));
        }
        let maximum = support.capabilities.max_coded_extent;
        if request.width > maximum.width || request.height > maximum.height {
            return Err(Unsupported::Resolution {
                width: request.width,
                height: request.height,
                max_width: maximum.width,
                max_height: maximum.height,
            });
        }
        Ok(())
    }

    fn open(&self, source: Arc<dyn VideoSource>, _options: DecodeOptions) -> Result<Box<dyn VideoDecoder>, VideoError> {
        // This check deliberately precedes demuxing. A device decline must not
        // leave a partly opened reader or any Vulkan resource behind.
        let support = self
            .device_support()
            .map_err(|reason| VideoError::Unsupported(reason.to_string()))?
            .clone();
        let interop = self.interop.clone().ok_or_else(|| {
            VideoError::Unsupported("the renderer does not expose a Vulkan device to video decode".to_owned())
        })?;
        VulkanDecoder::open(self.gpu.clone(), interop, support, source)
            .map(|decoder| Box::new(decoder) as Box<dyn VideoDecoder>)
    }
}

fn demuxable(container: &VideoContainer) -> bool {
    matches!(
        container,
        VideoContainer::WebM | VideoContainer::Matroska | VideoContainer::Mp4
    )
}
