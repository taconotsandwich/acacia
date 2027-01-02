//! Device ids as the engine writes them, `backend:device`, and as cpal's
//! hosts take them. The two differ where cpal names a host otherwise than
//! [`AudioBackend::id`] does, so every id read or shown goes through here.

use super::AudioBackend;

type HostOf = fn(AudioBackend) -> Option<cpal::HostId>;

/// The cpal id behind an engine device id.
pub fn parse(id: &str) -> Result<cpal::DeviceId, cpal::Error> {
    parse_with(id, crate::engine::backend_host_id)
}

/// The engine's device id for a cpal one.
pub fn format(id: &cpal::DeviceId) -> String {
    format_with(id, crate::engine::backend_host_id)
}

fn parse_with(id: &str, host_of: HostOf) -> Result<cpal::DeviceId, cpal::Error> {
    let (name, device) = id.split_once(':').ok_or_else(|| {
        cpal::Error::with_message(
            cpal::ErrorKind::InvalidInput,
            format!("{id:?} is not of the form \"backend:device\""),
        )
    })?;
    let host = AudioBackend::ALL
        .iter()
        .copied()
        .find(|backend| crate::engine::backend_id(*backend).eq_ignore_ascii_case(name))
        .and_then(host_of)
        .ok_or_else(|| {
            cpal::Error::with_message(
                cpal::ErrorKind::UnsupportedOperation,
                format!("audio backend {name:?} is not available in this build"),
            )
        })?;
    Ok(cpal::DeviceId::new(host, device))
}

fn format_with(id: &cpal::DeviceId, host_of: HostOf) -> String {
    let backend = AudioBackend::ALL
        .iter()
        .copied()
        .find(|backend| host_of(*backend) == Some(id.host()));
    format!(
        "{}:{}",
        backend.map_or_else(|| id.host().name(), crate::engine::backend_id),
        id.id()
    )
}

#[cfg(test)]
#[path = "../tests/backend/device_id.rs"]
mod tests;
