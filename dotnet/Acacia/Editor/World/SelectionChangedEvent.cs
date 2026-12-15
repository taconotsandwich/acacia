namespace Acacia.Editor.World;

public sealed record SelectionChangedEvent(
    IReadOnlyList<NodeRef> Previous,
    IReadOnlyList<NodeRef> Current);
