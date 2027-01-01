using Acacia.Engine;

namespace Acacia.Editor.Authoring;

/// <param name="Id">Names this entry.</param>
/// <param name="MenuPath">The entry's slash-separated path in the create menu.</param>
/// <param name="DisplayName">The name the create menu shows.</param>
/// <param name="Dimension">The dimension of the node the entry creates.</param>
/// <param name="Components">The components the new node holds.</param>
/// <param name="Icon">A built-in editor icon id.</param>
/// <param name="Order">Sort order within the menu.</param>
/// <param name="PlaceInView">
/// Whether a new 2D or 3D node goes to the middle of the world viewport. A general node has no place.
/// </param>
/// <param name="CommandId">The command that creates the node, or null to create it from this entry.</param>
public sealed record NodeCreationDescriptor(
    string Id,
    string MenuPath,
    string DisplayName,
    NodeDimension Dimension,
    IReadOnlyList<ComponentTypeRef> Components,
    string Icon,
    int Order,
    bool PlaceInView = false,
    string? CommandId = null
);
