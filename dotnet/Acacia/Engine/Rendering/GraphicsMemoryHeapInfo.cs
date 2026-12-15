#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record GraphicsMemoryHeapInfo(
    uint Index,
    GraphicsMemoryProperties Properties,
    GraphicsFact<ulong> BudgetBytes,
    GraphicsFact<ulong> UsedBytes
);
