#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record GraphicsQueueInfo(
    uint FamilyIndex,
    uint QueueCount,
    GraphicsQueueCapabilities Capabilities);
