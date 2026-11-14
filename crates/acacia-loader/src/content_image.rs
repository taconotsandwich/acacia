//! Binary container for the content blob booted by generated no_std hosts.
//!
//! The image stores one runtime manifest followed by path-addressed settings and
//! node payloads. Decoding borrows every payload and path from the input image,
//! while rejecting malformed lengths, duplicate section paths, and trailing data.

use crate::binary_manifest::{self, RuntimeManifest};
use crate::error::AssetError;
use acacia_binary::binary_io::{read_str, read_u32};
#[cfg(any(feature = "authoring", test))]
use acacia_binary::binary_io::{write_str, write_u32};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

const MAGIC: [u8; 4] = *b"ACIM";
const CONTENT_IMAGE_VERSION: u32 = 1;

/// A path-addressed payload borrowed from a [`ContentImage`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImageEntry<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
}

/// A decoded content image whose paths and payloads borrow from the input bytes.
#[derive(Debug)]
pub struct ContentImage<'a> {
    runtime: &'a [u8],
    settings: Vec<ImageEntry<'a>>,
    nodes: Vec<ImageEntry<'a>>,
}

impl<'a> ContentImage<'a> {
    /// Decode a complete content image from `bytes`.
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, ContentImageError> {
        let mut pos = 0usize;
        let magic = read_bytes(bytes, &mut pos, MAGIC.len())?;
        if magic != MAGIC {
            return Err(ContentImageError::BadMagic);
        }

        let version = read_u32(bytes, &mut pos)?;
        if version != CONTENT_IMAGE_VERSION {
            return Err(ContentImageError::UnsupportedVersion(version));
        }

        let runtime = read_blob(bytes, &mut pos)?;
        let settings = read_entries(bytes, &mut pos)?;
        let nodes = read_entries(bytes, &mut pos)?;
        if pos != bytes.len() {
            return Err(ContentImageError::Malformed(format_trailing_bytes(
                bytes.len() - pos,
            )));
        }

        Ok(Self {
            runtime,
            settings,
            nodes,
        })
    }

    /// Return the encoded ARUN runtime manifest bytes.
    pub fn runtime_bytes(&self) -> &'a [u8] {
        self.runtime
    }

    /// Decode the image's ARUN runtime manifest.
    pub fn runtime_manifest(&self) -> Result<RuntimeManifest, AssetError> {
        binary_manifest::from_bytes(self.runtime)
    }

    /// Iterate over settings entries in image order.
    pub fn settings(&self) -> impl Iterator<Item = ImageEntry<'a>> + '_ {
        self.settings.iter().copied()
    }

    /// Iterate over node entries in image order.
    pub fn nodes(&self) -> impl Iterator<Item = ImageEntry<'a>> + '_ {
        self.nodes.iter().copied()
    }

    /// Find a settings payload by its path.
    pub fn setting(&self, path: &str) -> Option<&'a [u8]> {
        self.settings
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.bytes)
    }

    /// Find a node payload by its path.
    pub fn node(&self, path: &str) -> Option<&'a [u8]> {
        self.nodes
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.bytes)
    }
}

/// Errors produced while decoding or building a content image.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ContentImageError {
    /// The image magic did not match `b"ACIM"`.
    #[error("invalid content image magic")]
    BadMagic,
    /// The image version is not supported.
    #[error("content image: unsupported version {0}; expected {CONTENT_IMAGE_VERSION}")]
    UnsupportedVersion(u32),
    /// The image structure or one of its declared lengths is malformed.
    #[error("malformed content image: {0}")]
    Malformed(String),
    /// A section contains the same path more than once.
    #[error("duplicate content image entry: {0}")]
    DuplicateEntry(String),
}

impl From<acacia_binary::BinaryError> for ContentImageError {
    fn from(error: acacia_binary::BinaryError) -> Self {
        Self::Malformed(error.to_string())
    }
}

fn read_entries<'a>(
    bytes: &'a [u8],
    pos: &mut usize,
) -> Result<Vec<ImageEntry<'a>>, ContentImageError> {
    let count = read_u32(bytes, pos)? as usize;
    let mut entries = Vec::new();
    for _ in 0..count {
        let path = read_str(bytes, pos)?;
        if entries
            .iter()
            .any(|entry: &ImageEntry<'_>| entry.path == path)
        {
            return Err(ContentImageError::DuplicateEntry(path.to_string()));
        }
        let payload = read_blob(bytes, pos)?;
        entries.push(ImageEntry {
            path,
            bytes: payload,
        });
    }
    Ok(entries)
}

fn read_blob<'a>(bytes: &'a [u8], pos: &mut usize) -> Result<&'a [u8], ContentImageError> {
    let len = read_u32(bytes, pos)? as usize;
    read_bytes(bytes, pos, len)
}

fn read_bytes<'a>(
    bytes: &'a [u8],
    pos: &mut usize,
    len: usize,
) -> Result<&'a [u8], ContentImageError> {
    let end = pos
        .checked_add(len)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| {
            ContentImageError::Malformed(
                "declared content image length exceeds the input".to_string(),
            )
        })?;
    let value = &bytes[*pos..end];
    *pos = end;
    Ok(value)
}

fn format_trailing_bytes(count: usize) -> String {
    alloc::format!("{count} trailing bytes")
}

#[cfg(any(feature = "authoring", test))]
#[derive(Debug)]
struct OwnedImageEntry {
    path: String,
    bytes: Vec<u8>,
}

/// Authoring helper for constructing a content image.
#[cfg(any(feature = "authoring", test))]
#[derive(Debug)]
pub struct ContentImageBuilder {
    runtime: Vec<u8>,
    settings: Vec<OwnedImageEntry>,
    nodes: Vec<OwnedImageEntry>,
}

#[cfg(any(feature = "authoring", test))]
impl ContentImageBuilder {
    /// Start an image containing the encoded ARUN `runtime` manifest.
    pub fn new(runtime: Vec<u8>) -> Self {
        Self {
            runtime,
            settings: Vec::new(),
            nodes: Vec::new(),
        }
    }

    /// Add a settings payload at `path`.
    pub fn add_setting(
        &mut self,
        path: impl Into<String>,
        bytes: impl Into<Vec<u8>>,
    ) -> Result<(), ContentImageError> {
        add_entry(&mut self.settings, path.into(), bytes.into())
    }

    /// Add a node payload at `path`.
    pub fn add_node(
        &mut self,
        path: impl Into<String>,
        bytes: impl Into<Vec<u8>>,
    ) -> Result<(), ContentImageError> {
        add_entry(&mut self.nodes, path.into(), bytes.into())
    }

    /// Encode this builder as a complete content image.
    pub fn encode(self) -> Result<Vec<u8>, ContentImageError> {
        let mut output = Vec::new();
        output.extend_from_slice(&MAGIC);
        write_u32(&mut output, CONTENT_IMAGE_VERSION);
        write_blob(&mut output, &self.runtime)?;
        write_entries(&mut output, &self.settings)?;
        write_entries(&mut output, &self.nodes)?;
        Ok(output)
    }
}

#[cfg(any(feature = "authoring", test))]
fn add_entry(
    entries: &mut Vec<OwnedImageEntry>,
    path: String,
    bytes: Vec<u8>,
) -> Result<(), ContentImageError> {
    if path.len() > u16::MAX as usize {
        return Err(ContentImageError::Malformed(
            "content image entry path exceeds u16::MAX bytes".to_string(),
        ));
    }
    if entries.iter().any(|entry| entry.path == path) {
        return Err(ContentImageError::DuplicateEntry(path));
    }
    entries.push(OwnedImageEntry { path, bytes });
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
fn write_entries(
    output: &mut Vec<u8>,
    entries: &[OwnedImageEntry],
) -> Result<(), ContentImageError> {
    write_u32(output, checked_u32(entries.len(), "entry count")?);
    for entry in entries {
        write_str(output, &entry.path)?;
        write_blob(output, &entry.bytes)?;
    }
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
fn write_blob(output: &mut Vec<u8>, bytes: &[u8]) -> Result<(), ContentImageError> {
    write_u32(output, checked_u32(bytes.len(), "payload length")?);
    output.extend_from_slice(bytes);
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
fn checked_u32(value: usize, description: &str) -> Result<u32, ContentImageError> {
    u32::try_from(value).map_err(|_| {
        ContentImageError::Malformed(alloc::format!(
            "content image {description} exceeds u32::MAX"
        ))
    })
}

#[cfg(test)]
#[path = "tests/content_image/mod.rs"]
mod tests;
