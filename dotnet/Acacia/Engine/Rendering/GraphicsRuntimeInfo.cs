#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record GraphicsRuntimeInfo(
    GraphicsBackendInfo ActiveBackend,
    GraphicsAdapterInfo Adapter,
    IReadOnlyList<GraphicsSelectionAttempt> SelectionAttempts
);
