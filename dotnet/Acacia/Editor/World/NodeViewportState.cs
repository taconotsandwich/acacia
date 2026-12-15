namespace Acacia.Editor.World;

public sealed record NodeViewportState(
    bool VisibleInViewport = true,
    bool Pickable = true,
    bool Locked = false);
