using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Viewports;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void StartupSession_DeclaresGizmoDrawersAndRunsOneBatchInItsOrder()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(GizmoDrawerFixture).Assembly.Location });
        var component = typeof(GizmoTurret).FullName!;
        var type = typeof(GizmoDrawerFixture).FullName!;
        Assert.Equal(
            new[]
            {
                new GizmoDrawerDeclaration(component, type, nameof(GizmoDrawerFixture.DrawAim), true, true),
                new GizmoDrawerDeclaration(component, type, "DrawBroken", false, true),
                new GizmoDrawerDeclaration(component, type, nameof(GizmoDrawerFixture.DrawRange), true, false),
            },
            session.Declarations.Gizmos);

        var request = new
        {
            component,
            targets = new object[]
            {
                Target("turret-a", selected: true, new[] { 1f, 2f, 3f }, new { range = 4.5 }),
                Target("turret-b", selected: false, new[] { 5f, 0f, 0f }, new { }),
            },
            runs = new object[]
            {
                new { typeName = type, method = "DrawAim", targets = new[] { 0, 1 } },
                new { typeName = type, method = "DrawBroken", targets = new[] { 1 } },
                new { typeName = type, method = "DrawRange", targets = new[] { 0 } },
                new { typeName = type, method = "DrawMissing", targets = new[] { 0 } },
            },
        };
        using var result = JsonDocument.Parse(session.DrawGizmos(JsonSerializer.SerializeToUtf8Bytes(request)));

        // The drawers run in the batch's order; the call that throws draws
        // nothing, and the drawers around it still draw.
        Assert.Equal(
            "[" +
            """{"kind":"line","color":[0,1,0,1],"from":[1,2,3],"to":[1,3,3]},""" +
            """{"kind":"line","color":[0,1,0,1],"from":[5,0,0],"to":[6,0,0]},""" +
            """{"kind":"wireSphere","color":[1,1,1,1],"center":[1,2,3],"radius":4.5}""" +
            "]",
            result.RootElement.GetProperty("shapes").GetRawText());
        Assert.Equal(
            new[]
            {
                $"Gizmo drawer '{type}.DrawBroken' failed on node 'turret-b': KeyNotFoundException: " +
                    $"Node 'turret-b' has no authored value for field 'missing' of {component}.",
                $"Gizmo drawer '{type}.DrawMissing' is not loaded.",
            },
            result.RootElement.GetProperty("errors").EnumerateArray().Select(error => error.GetString()));
    }

    [Fact]
    public void EditorGizmos_DrawOnlyInsideADrawer()
    {
        var error = Assert.Throws<InvalidOperationException>(() => EditorGizmos.DrawLine(Vector3.Zero, Vector3.One));
        Assert.Equal("EditorGizmos draws only inside a [DrawGizmo] method.", error.Message);
    }

    [Fact]
    public void EditorGizmos_DrawBoxesDiscsRectsAndPoints()
    {
        var drawer = new GizmoDrawerEntry("game.Lamp", "Fixture", "Draw", GizmoType.Selected, _ =>
        {
            var center = new Vector3(1, 2, 3);
            EditorGizmos.DrawWireBox(center, Quaternion.Identity, new Vector3(1, 2, 3));
            EditorGizmos.DrawWireDisc(center, Vector3.UnitZ, 0.5f);
            EditorGizmos.DrawWireRect(center, Quaternion.Identity, new Vector2(2, 1));
            EditorGizmos.DrawPoint(center, Color.Blue);
        });
        var request = new
        {
            component = "game.Lamp",
            targets = new[] { Target("lamp", selected: true, new[] { 1f, 2f, 3f }, new { }) },
            runs = new[] { new { typeName = "Fixture", method = "Draw", targets = new[] { 0 } } },
        };
        using var result = JsonDocument.Parse(GizmoDrawers.Draw(new[] { drawer }, JsonSerializer.SerializeToUtf8Bytes(request)));

        Assert.Equal(
            "[" +
            """{"kind":"wireBox","color":[1,1,1,1],"center":[1,2,3],"size":[1,2,3],"rotation":[0,0,0,1]},""" +
            """{"kind":"wireDisc","color":[1,1,1,1],"center":[1,2,3],"radius":0.5,"normal":[0,0,1]},""" +
            """{"kind":"wireRect","color":[1,1,1,1],"center":[1,2,3],"size":[2,1],"rotation":[0,0,0,1]},""" +
            """{"kind":"point","color":[0,0,1,1],"position":[1,2,3]}""" +
            "]",
            result.RootElement.GetProperty("shapes").GetRawText());
        Assert.Empty(result.RootElement.GetProperty("errors").EnumerateArray());
        Assert.Equal("normal", Assert.Throws<ArgumentException>(() => EditorGizmos.DrawWireDisc(Vector3.Zero, Vector3.Zero, 1)).ParamName);
        Assert.Equal("rotation", Assert.Throws<ArgumentException>(() => EditorGizmos.DrawWireRect(Vector3.Zero, default, Vector2.One)).ParamName);
    }

    private static object Target(string node, bool selected, float[] position, object fields) => new
    {
        node,
        selected,
        position,
        rotation = new[] { 0f, 0f, 0f, 1f },
        scale = new[] { 1f, 1f, 1f },
        fields,
    };
}

/// <summary>The script the gizmo fixture draws for; abstract, so nothing registers it.</summary>
public abstract class GizmoTurret : AcaciaScript
{
}

public static class GizmoDrawerFixture
{
    // Points up for a selected node and along X otherwise.
    [DrawGizmo(GizmoType.Selected | GizmoType.NotSelected)]
    public static void DrawAim(GizmoTarget<GizmoTurret> target, GizmoType type) =>
        EditorGizmos.DrawLine(
            target.Position,
            target.Position + (type == GizmoType.Selected ? Vector3.UnitY : Vector3.UnitX),
            Color.Green);

    [DrawGizmo(GizmoType.Selected)]
    public static void DrawRange(GizmoTarget<GizmoTurret> target, GizmoType type) =>
        EditorGizmos.DrawWireSphere(target.Position, target.Get<float>("range"));

    [DrawGizmo(GizmoType.NotSelected)]
    private static void DrawBroken(GizmoTarget<GizmoTurret> target, GizmoType type)
    {
        EditorGizmos.DrawWireCube(target.Position, Vector3.One);
        EditorGizmos.DrawWireSphere(target.Position, target.Get<float>("missing"));
    }
}
