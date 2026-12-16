#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsSelectionAdapter(
    ulong BackendId,
    uint BackendAdapterIndex,
    string Name,
    GraphicsDeviceClass DeviceClass,
    GraphicsFact<GraphicsAddressSpace> AddressSpace,
    GraphicsFact<GraphicsPowerClass> PowerClass
);
