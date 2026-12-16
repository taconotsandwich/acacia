#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsRuntimeInfo(
    GraphicsBackendInfo ActiveBackend,
    GraphicsAdapterInfo Adapter,
    IReadOnlyList<GraphicsSelectionAttempt> SelectionAttempts
);
