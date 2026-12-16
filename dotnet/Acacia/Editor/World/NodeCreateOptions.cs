using Acacia.Engine;

namespace Acacia.Editor.World;

/// <summary>
/// Options for creating a world node. Leave <paramref name="Parent"/> unset (its
/// <see langword="null"/> default, serialized as wire null) to create at the top
/// level of the open node file; set it to nest the new node under that parent.
/// Placement is deterministic and never depends on the current editor selection.
/// <paramref name="Dimension"/> is required and pins the new node's kind. A
/// general node has no transform of any kind, so combining
/// <see cref="NodeDimension.General"/> with <paramref name="Transform"/> is an
/// error.
/// </summary>
public sealed record NodeCreateOptions(
    string Name,
    NodeDimension Dimension,
    NodeRef? Parent = null,
    NodePose3D? Transform = null
);
