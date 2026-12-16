#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsQueueInfo(uint FamilyIndex, uint QueueCount, GraphicsQueueCapabilities Capabilities);
