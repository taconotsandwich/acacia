#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsAdapterInfo(
    ulong BackendId,
    uint BackendAdapterIndex,
    string Name,
    uint? VendorId,
    uint? DeviceId,
    string? Driver,
    GraphicsDeviceClass DeviceClass,
    GraphicsFact<GraphicsAddressSpace> AddressSpace,
    GraphicsFact<GraphicsPowerClass> PowerClass,
    GraphicsFact<bool> Removable,
    GraphicsFact<bool> Headless,
    IReadOnlyList<GraphicsQueueInfo> Queues,
    IReadOnlyList<GraphicsMemoryHeapInfo> MemoryHeaps,
    GraphicsCapabilitiesInfo Capabilities
);
