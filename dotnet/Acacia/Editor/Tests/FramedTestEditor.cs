using System.Numerics;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Frames its node by a box of the script's <c>Size</c> standing on the
/// node's origin; with no size it tries to give itself one, which it may not.
/// </summary>
public sealed class FramedTestEditor : ComponentEditor<FramedTestScript>
{
    protected override Aabb3D? GetFrameBounds(InspectorTarget<FramedTestScript> target)
    {
        var size = target.Get(s => s.Size);
        if (size == Vector3.Zero)
        {
            target.Set(s => s.Size, Vector3.One);
        }

        return Aabb3D.FromCenterSize(new Vector3(0, size.Y / 2, 0), size);
    }

    [Fact]
    public void ComponentEditorRegistry_DeclaresWhichEditorsAndDrawersSupportMultiEdit()
    {
        var registry = ComponentEditorRegistry.Create(
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)[]
            {
                (
                    ComponentEditorLevel.Project,
                    "Project",
                    [
                        new("multi", "MultiEdit", () => new MultiEditTestEditor()),
                        new("single", "Single", () => new CameraFollowTestEditor()),
                    ]
                ),
            },
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<FieldDrawerEntry> Drawers)[]
            {
                (
                    ComponentEditorLevel.Project,
                    "Project",
                    [
                        new("multi", "MultiEdit", () => new MultiEditTestDrawer()),
                        new("single", "Single", () => new SliderTestDrawer()),
                    ]
                ),
            }
        );

        Assert.Equal(
            new[]
            {
                new ComponentEditorDeclaration("multi", "MultiEdit", "project", true),
                new ComponentEditorDeclaration("single", "Single", "project", false),
            },
            registry.Declarations
        );
        Assert.Equal(
            new[]
            {
                new FieldDrawerDeclaration("multi", "MultiEdit", "project", true),
                new FieldDrawerDeclaration("single", "Single", "project", false),
            },
            registry.FieldDrawerDeclarations
        );
    }
}
