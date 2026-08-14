#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record GraphicsRuntimeInfo(
    GraphicsBackendInfo ActiveBackend,
    GraphicsAdapterInfo Adapter,
    IReadOnlyList<GraphicsSelectionAttempt> SelectionAttempts);

public sealed record GraphicsBackendInfo(ulong Id, string Name);

public enum GraphicsDeviceClass
{
    Integrated,
    Discrete,
    External,
    Virtual,
    Software,
    Other,
    Unknown,
}

public enum GraphicsAddressSpace
{
    Unified,
    Separate,
    Mixed,
    Unknown,
}

public enum GraphicsPowerClass
{
    Efficiency,
    Balanced,
    Performance,
    Variable,
    Unknown,
}

public enum GraphicsFactQuality
{
    Exact,
    Estimated,
    Inferred,
    Unavailable,
}

public readonly record struct GraphicsFact<T>
{
    private readonly T _value;

    internal GraphicsFact(GraphicsFactQuality quality, T value)
    {
        Quality = quality;
        _value = value;
    }

    public GraphicsFactQuality Quality { get; }
    public bool IsAvailable => Quality != GraphicsFactQuality.Unavailable;
    public T Value => IsAvailable
        ? _value
        : throw new InvalidOperationException("This graphics fact is unavailable.");
}

[Flags]
public enum GraphicsQueueCapabilities : byte
{
    None = 0,
    Graphics = 1 << 0,
    Compute = 1 << 1,
    Transfer = 1 << 2,
    Present = 1 << 3,
}

[Flags]
public enum GraphicsMemoryProperties : ushort
{
    None = 0,
    DeviceLocal = 1 << 0,
    HostVisible = 1 << 1,
    HostCoherent = 1 << 2,
    HostCached = 1 << 3,
    LazilyAllocated = 1 << 4,
}

public sealed record GraphicsQueueInfo(
    uint FamilyIndex,
    uint QueueCount,
    GraphicsQueueCapabilities Capabilities);

public sealed record GraphicsMemoryHeapInfo(
    uint Index,
    GraphicsMemoryProperties Properties,
    GraphicsFact<ulong> BudgetBytes,
    GraphicsFact<ulong> UsedBytes);

public sealed record GraphicsAdapterInfo(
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
    GraphicsCapabilitiesInfo Capabilities);

public enum GraphicsSelectionOutcome
{
    EnumerationFailed,
    BackendIdentityMismatch,
    RejectedBySoftwarePolicy,
    MissingRequirements,
    OpenFailed,
    Selected,
}

public sealed record GraphicsSelectionAdapter(
    ulong BackendId,
    uint BackendAdapterIndex,
    string Name,
    GraphicsDeviceClass DeviceClass,
    GraphicsFact<GraphicsAddressSpace> AddressSpace,
    GraphicsFact<GraphicsPowerClass> PowerClass);

public sealed record GraphicsSelectionAttempt(
    GraphicsBackendInfo Backend,
    GraphicsSelectionAdapter? Adapter,
    GraphicsSelectionOutcome Outcome,
    string? Detail,
    ulong? ReportedBackendId);
