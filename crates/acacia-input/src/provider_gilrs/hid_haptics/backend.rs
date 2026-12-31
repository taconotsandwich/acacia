//! The platform's HID devices through hidapi.

use hidapi::{BusType, HidApi, HidDevice};

use super::report::Transport;
use super::worker::{HidBackend, HidHandle, HidInterface};

/// hidapi, started when the first pad is looked for.
#[derive(Default)]
pub(super) struct HidApiBackend {
    api: Option<HidApi>,
}

impl HidBackend for HidApiBackend {
    type Handle = HidDevice;

    fn interfaces(&mut self, vendor: u16, product: u16) -> Vec<HidInterface> {
        if self.api.is_none() {
            match HidApi::new() {
                Ok(api) => self.api = Some(api),
                Err(error) => tracing::warn!("gamepad output not supported: hidapi did not start: {error}"),
            }
        }
        let Some(api) = &mut self.api else {
            return Vec::new();
        };
        let listed = api.reset_devices().and_then(|()| api.add_devices(vendor, product));
        if let Err(error) = listed {
            tracing::warn!("gamepad output not supported: the HID devices could not be listed: {error}");
            return Vec::new();
        }
        api.device_list()
            .map(|info| HidInterface {
                path: info.path().to_owned(),
                usage_page: info.usage_page(),
                usage: info.usage(),
                transport: match info.bus_type() {
                    BusType::Usb => Some(Transport::Usb),
                    BusType::Bluetooth => Some(Transport::Bluetooth),
                    _ => None,
                },
            })
            .collect()
    }

    fn open(&mut self, interface: &HidInterface) -> Option<HidDevice> {
        self.api.as_ref()?.open_path(&interface.path).ok()
    }
}

impl HidHandle for HidDevice {
    fn write(&mut self, report: &[u8]) -> bool {
        HidDevice::write(self, report).is_ok()
    }
}
