use acacia_rhi::{DeviceClass, PhysicalDeviceId};

pub(super) fn device_class(value: wgpu::DeviceType) -> DeviceClass {
    match value {
        wgpu::DeviceType::IntegratedGpu => DeviceClass::Integrated,
        wgpu::DeviceType::DiscreteGpu => DeviceClass::Discrete,
        wgpu::DeviceType::VirtualGpu => DeviceClass::Virtual,
        wgpu::DeviceType::Cpu => DeviceClass::Software,
        wgpu::DeviceType::Other => DeviceClass::Other,
    }
}

pub(super) fn physical_device_id(info: &wgpu::AdapterInfo) -> Option<PhysicalDeviceId> {
    (!info.device_pci_bus_id.is_empty())
        .then(|| PhysicalDeviceId::Pci(info.device_pci_bus_id.clone()))
}

pub(super) fn driver_description(info: &wgpu::AdapterInfo) -> Option<String> {
    match (info.driver.is_empty(), info.driver_info.is_empty()) {
        (true, true) => None,
        (false, true) => Some(info.driver.clone()),
        (true, false) => Some(info.driver_info.clone()),
        (false, false) => Some(format!("{} ({})", info.driver, info.driver_info)),
    }
}
