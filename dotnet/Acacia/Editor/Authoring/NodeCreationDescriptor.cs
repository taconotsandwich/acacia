using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

public sealed record NodeCreationDescriptor(
    string Id,
    string MenuPath,
    string DisplayName,
    NodeDimension Dimension,
    IReadOnlyList<ComponentTypeRef> Components,
    string IconId,
    int Order,
    NodeCreationPlacement Placement = NodeCreationPlacement.None,
    string? CommandId = null
);
