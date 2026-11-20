/// The device as the backend opened it.
#[derive(Clone)]
pub struct DeviceFormat {
    pub buffering: crate::AudioStreamBuffering,
    pub id: String,
    pub name: String,
    pub channels: u16,
    pub sample_rate: u32,
}
