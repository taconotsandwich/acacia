using System.Numerics;
using System.Text;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Engine;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    // The color EditorGizmos draws in when none is given: the editor
    // theme's text color, #ececf2.
    private const string ThemeTextRgba = "[0.9254902,0.9254902,0.9490196,1]";

    [Fact]
    public void StartupSession_DeclaresGizmoDrawersAndRunsOneBatchInItsOrder()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(GizmoDrawerFixture).Assembly.Location }
        );
        var component = typeof(GizmoTurret).FullName!;
        var type = typeof(GizmoDrawerFixture).FullName!;
        Assert.Equal(
            new[]
            {
                new GizmoDrawerDeclaration(component, type, nameof(GizmoDrawerFixture.DrawAim), true, true),
                new GizmoDrawerDeclaration(component, type, "DrawBroken", false, true),
                new GizmoDrawerDeclaration(component, type, nameof(GizmoDrawerFixture.DrawRange), true, false),
            },
            session.Declarations.Gizmos
        );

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
                new
                {
                    typeName = type,
                    method = "DrawAim",
                    targets = new[] { 0, 1 },
                },
                new
                {
                    typeName = type,
                    method = "DrawBroken",
                    targets = new[] { 1 },
                },
                new
                {
                    typeName = type,
                    method = "DrawRange",
                    targets = new[] { 0 },
                },
                new
                {
                    typeName = type,
                    method = "DrawMissing",
                    targets = new[] { 0 },
                },
            },
        };
        using var result = JsonDocument.Parse(session.DrawGizmos(JsonSerializer.SerializeToUtf8Bytes(request)));

        // The drawers run in the batch's order; the call that throws draws
        // nothing, and the drawers around it still draw.
        Assert.Equal(
            "["
                + """{"kind":"line","color":[0,1,0,1],"from":[1,2,3],"to":[1,3,3]},"""
                + """{"kind":"line","color":[0,1,0,1],"from":[5,0,0],"to":[6,0,0]},"""
                + $$"""{"kind":"wireSphere","color":{{ThemeTextRgba}},"center":[1,2,3],"radius":4.5}"""
                + "]",
            result.RootElement.GetProperty("shapes").GetRawText()
        );
        Assert.Equal(
            new[]
            {
                $"Gizmo drawer '{type}.DrawBroken' failed on node 'turret-b': KeyNotFoundException: "
                    + $"Node 'turret-b' has no authored value for field 'missing' of {component}.",
                $"Gizmo drawer '{type}.DrawMissing' is not loaded.",
            },
            result.RootElement.GetProperty("errors").EnumerateArray().Select(error => error.GetString())
        );
    }

    [Fact]
    public void EditorGizmos_DrawOnlyInsideADrawer()
    {
        var error = Assert.Throws<InvalidOperationException>(() => EditorGizmos.Line(Vector3.Zero, Vector3.One));
        Assert.Equal("EditorGizmos draws only inside a [DrawGizmo] method.", error.Message);
    }

    [Fact]
    public void EditorGizmos_DrawBoxesAndCircles()
    {
        var drawer = new GizmoDrawerEntry("game.Lamp", "Fixture", "Draw", GizmoType.Selected, _ =>
        {
            var center = new Vector3(1, 2, 3);
            EditorGizmos.WireBox(
                new NodePose3D(center, Quaternion.Identity, new Vector3(1, 2, 1)),
                new Vector3(1, 1, 3)
            );
            EditorGizmos.WireBox(default(NodePose3D), Vector3.One);
            EditorGizmos.Circle(center, Vector3.UnitZ, 0.5f);
        });
        var request = new
        {
            component = "game.Lamp",
            targets = new[] { Target("lamp", selected: true, new[] { 1f, 2f, 3f }, new { }) },
            runs = new[]
            {
                new
                {
                    typeName = "Fixture",
                    method = "Draw",
                    targets = new[] { 0 },
                },
            },
        };
        using var result = JsonDocument.Parse(
            GizmoDrawers.Draw(new[] { drawer }, JsonSerializer.SerializeToUtf8Bytes(request))
        );

        Assert.Equal(
            "["
                + $$"""{"kind":"wireBox","color":{{ThemeTextRgba}},"center":[1,2,3]"""
                + ""","size":[1,2,3],"rotation":[0,0,0,1]},"""
                + $$"""{"kind":"wireBox","color":{{ThemeTextRgba}},"center":[0,0,0]"""
                + ""","size":[1,1,1],"rotation":[0,0,0,1]},"""
                + $$"""{"kind":"wireDisc","color":{{ThemeTextRgba}},"center":[1,2,3],"radius":0.5,"normal":[0,0,1]}"""
                + "]",
            result.RootElement.GetProperty("shapes").GetRawText()
        );
        Assert.Empty(result.RootElement.GetProperty("errors").EnumerateArray());
        Assert.Equal(
            "normal",
            Assert.Throws<ArgumentException>(() => EditorGizmos.Circle(Vector3.Zero, Vector3.Zero, 1)).ParamName
        );
    }

    [Fact]
    public void EditorGizmos_DrawExtendedShapesAndViewportEnums()
    {
        Assert.Equal("universal", ViewportTool.Universal.Id);
        Assert.Equal("rect", ViewportTool.Rect.Id);

        var drawer = new GizmoDrawerEntry("game.Rich", "Fixture", "Draw", GizmoType.Selected, _ =>
        {
            var center = new Vector3(1, 2, 3);
            var pose = new NodePose3D(center, Quaternion.Identity, Vector3.One);
            EditorGizmos.BoxFilled(center, Vector3.One);
            EditorGizmos.SphereFilled(center, 1.5f);
            EditorGizmos.Arrow(center, center + Vector3.UnitY, 0.25f);
            EditorGizmos.Arc(center, Vector3.UnitY, Vector3.UnitX, 1f, MathF.PI);
            EditorGizmos.Capsule(pose, 0.5f, 2f);
            EditorGizmos.Cylinder(pose, 0.5f, 2f);
            EditorGizmos.Cone(center, Vector3.UnitY, 3f, MathF.PI / 2f);
            EditorGizmos.Polyline([center, center + Vector3.UnitX], closed: true);
            EditorGizmos.Cross(center, 1f);
            EditorGizmos.Axes(pose, 1f);
            EditorGizmos.Marker(center, 8f, GizmoMarkerShape.Diamond);
            EditorGizmos.Label(center, "Tag");
        });
        var request = new
        {
            component = "game.Rich",
            targets = new[] { Target("node", selected: true, new[] { 1f, 2f, 3f }, new { }) },
            runs = new[]
            {
                new
                {
                    typeName = "Fixture",
                    method = "Draw",
                    targets = new[] { 0 },
                },
            },
        };
        var json = GizmoDrawers.Draw(new[] { drawer }, JsonSerializer.SerializeToUtf8Bytes(request));
        using var result = JsonDocument.Parse(json);
        var shapes = result.RootElement.GetProperty("shapes").EnumerateArray().ToArray();
        // The host reads whole heights and a cone's base radius, the engine half heights and an angle.
        Assert.Equal(5f, shapes[4].GetProperty("height").GetSingle());
        Assert.Equal(4f, shapes[5].GetProperty("height").GetSingle());
        Assert.Equal(3f, shapes[6].GetProperty("radius").GetSingle(), 1e-5f);
        Assert.Equal(3f, shapes[6].GetProperty("height").GetSingle());
        Assert.Equal(12f, shapes[11].GetProperty("sizePx").GetSingle());
        var kinds = shapes.Select(e => e.GetProperty("kind").GetString()).ToArray();
        Assert.Equal(
            new[]
            {
                "box",
                "sphere",
                "arrow",
                "arc",
                "capsule",
                "cylinder",
                "cone",
                "polyline",
                "cross",
                "axes",
                "marker",
                "label",
            },
            kinds
        );
        Assert.Empty(result.RootElement.GetProperty("errors").EnumerateArray());
    }

    [Fact]
    public void EditorGizmos_DrawMarkerUsesGizmoMarkerShape()
    {
        var allShapes = new (GizmoMarkerShape Shape, string Wire)[]
        {
            (GizmoMarkerShape.Dot, "dot"),
            (GizmoMarkerShape.Ring, "ring"),
            (GizmoMarkerShape.Diamond, "diamond"),
            (GizmoMarkerShape.Cross, "cross"),
            (GizmoMarkerShape.Square, "square"),
            (GizmoMarkerShape.SquareOutline, "squareOutline"),
        };
        Assert.Equal(Enum.GetValues<GizmoMarkerShape>(), allShapes.Select(pair => pair.Shape));

        var drawer = new GizmoDrawerEntry("game.Marker", "Fixture", "Draw", GizmoType.Selected, _ =>
        {
            var center = new Vector3(1, 2, 3);
            foreach (var (shape, _) in allShapes)
            {
                EditorGizmos.Marker(center, 10f, shape, Color.Green);
            }
        });
        var request = new
        {
            component = "game.Marker",
            targets = new[] { Target("marker", selected: true, new[] { 1f, 2f, 3f }, new { }) },
            runs = new[]
            {
                new
                {
                    typeName = "Fixture",
                    method = "Draw",
                    targets = new[] { 0 },
                },
            },
        };
        using var result = JsonDocument.Parse(
            GizmoDrawers.Draw(new[] { drawer }, JsonSerializer.SerializeToUtf8Bytes(request))
        );
        var shapes = result.RootElement.GetProperty("shapes").EnumerateArray().ToArray();
        Assert.Equal(allShapes.Length, shapes.Length);
        for (int index = 0; index < allShapes.Length; index++)
        {
            var element = shapes[index];
            Assert.Equal("marker", element.GetProperty("kind").GetString());
            Assert.Equal(allShapes[index].Wire, element.GetProperty("shape").GetString());
            Assert.Equal(10f, element.GetProperty("sizePx").GetSingle());
        }
        Assert.Empty(result.RootElement.GetProperty("errors").EnumerateArray());
        Assert.Equal(
            "shape",
            Assert
                .Throws<ArgumentOutOfRangeException>(() => EditorGizmos.Marker(Vector3.Zero, 8f, (GizmoMarkerShape)99))
                .ParamName
        );
    }

    [Fact]
    public void GizmoDrawers_FailOnlyTheCallThatDrawsAShapeTheHostCannotRead()
    {
        var drawer = new GizmoDrawerEntry("game.Lamp", "Fixture", "Draw", GizmoType.Selected, target =>
        {
            switch (target.Node)
            {
                case "nan":
                    EditorGizmos.Line(new Vector3(float.NaN, 0, 0), Vector3.One);
                    break;
                case "infinite":
                    EditorGizmos.WireSphere(Vector3.Zero, float.PositiveInfinity);
                    break;
                case "unlabelled":
                    EditorGizmos.Label(Vector3.Zero, null!);
                    break;
                case "unshaped":
                    EditorGizmos.Marker(Vector3.Zero, 8f, (GizmoMarkerShape)99);
                    break;
                default:
                    EditorGizmos.Line(Vector3.Zero, Vector3.One, Color.Blue);
                    break;
            }
        });
        var nodes = new[] { "nan", "infinite", "unlabelled", "unshaped", "lamp" };
        var request = new
        {
            component = "game.Lamp",
            targets = nodes.Select(node => Target(node, selected: true, new[] { 0f, 0f, 0f }, new { })).ToArray(),
            runs = new[]
            {
                new
                {
                    typeName = "Fixture",
                    method = "Draw",
                    targets = new[] { 0, 1, 2, 3, 4 },
                },
            },
        };
        using var result = JsonDocument.Parse(
            GizmoDrawers.Draw(new[] { drawer }, JsonSerializer.SerializeToUtf8Bytes(request))
        );

        Assert.Equal(
            """[{"kind":"line","color":[0,0,1,1],"from":[0,0,0],"to":[1,1,1]}]""",
            result.RootElement.GetProperty("shapes").GetRawText()
        );
        string Failed(string node, Exception error) =>
            $"Gizmo drawer 'Fixture.Draw' failed on node '{node}': {error.GetType().Name}: {error.Message}";
        var notFinite = new ArgumentException("Gizmo geometry and colors must be finite.");
        Assert.Equal(
            new[]
            {
                Failed("nan", notFinite),
                Failed("infinite", notFinite),
                Failed("unlabelled", new ArgumentNullException("text")),
                Failed(
                    "unshaped",
                    new ArgumentOutOfRangeException("shape", (GizmoMarkerShape)99, "Unknown gizmo marker shape.")
                ),
            },
            result.RootElement.GetProperty("errors").EnumerateArray().Select(error => error.GetString())
        );
    }

    [Fact]
    public void ToolHandle_FactoriesValidateAndSerializeDeclarativeHandlesAndDecodeEvents()
    {
        var draw = new ToolDrawContext(Matrix4x4.Identity, new Vector2(800, 600));
        draw.Handle(ToolHandle.Position(1, new Vector3(1, 2, 3), Quaternion.Identity, label: "Move"));
        draw.Handle(ToolHandle.Rotation(2, Vector3.Zero, Quaternion.Identity));
        draw.Handle(ToolHandle.Scale(3, Vector3.Zero, Quaternion.Identity, Vector3.One));
        draw.Handle(ToolHandle.AxisSlider(4, Vector3.Zero, Vector3.UnitX, Color.Red, snap: false));
        draw.Handle(ToolHandle.FreeMove2D(5, new Vector2(1, 2), sizePx: 8f, shape: GizmoMarkerShape.Square));
        draw.Handle(ToolHandle.FreeMove3D(6, new Vector3(1, 2, 3), sizePx: 10f, shape: GizmoMarkerShape.Diamond));
        draw.Handle(ToolHandle.Radius2D(7, Vector2.Zero, 2.5f));
        draw.Handle(ToolHandle.Radius3D(8, Vector3.Zero, 3f, Vector3.UnitY));
        draw.Handle(ToolHandle.RotationDisc(9, Vector3.Zero, Vector3.UnitY, Quaternion.Identity));
        draw.Handle(ToolHandle.Bounds2D(10, Rect.FromMinMax(new Vector2(-1, -2), new Vector2(1, 2))));
        draw.Handle(ToolHandle.Bounds3D(11, new Aabb3D(new Vector3(-1), new Vector3(1))));
        draw.Handle(ToolHandle.Button2D(12, new Vector2(0.5f, 0.5f), 12f, GizmoMarkerShape.Dot));
        draw.Handle(ToolHandle.Button3D(13, new Vector3(0.5f, 0.5f, 0.5f), 14f, GizmoMarkerShape.Ring));

        // Duplicate id in one draw throws naming the id.
        var duplicate = Assert.Throws<ArgumentException>(() => draw.Handle(ToolHandle.Button2D(5, Vector2.Zero)));
        Assert.Contains("5", duplicate.Message);

        // Non-finite, zero, negative, and inverted bounds are rejected.
        Assert.Throws<ArgumentException>(() => ToolHandle.FreeMove2D(99, new Vector2(float.NaN, 0f)));
        Assert.Throws<ArgumentException>(() => ToolHandle.AxisSlider(99, Vector3.Zero, Vector3.Zero));
        Assert.Throws<ArgumentException>(() => ToolHandle.Rotation(99, Vector3.Zero, default));
        Assert.Throws<ArgumentOutOfRangeException>(() => ToolHandle.Radius2D(99, Vector2.Zero, -1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => ToolHandle.Button3D(99, Vector3.Zero, -2f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            ToolHandle.FreeMove2D(99, Vector2.Zero, shape: (GizmoMarkerShape)99)
        );
        Assert.Throws<ArgumentException>(() =>
            ToolHandle.Bounds3D(99, new Aabb3D(new Vector3(2, 0, 0), new Vector3(1, 1, 1)))
        );

        using var document = JsonDocument.Parse(draw.ToBytes());
        var handles = document.RootElement.GetProperty("handles").EnumerateArray().ToArray();
        Assert.Equal(13, handles.Length);
        Assert.Equal("Move", handles[0].GetProperty("label").GetString());
        Assert.True(handles[0].GetProperty("snap").GetBoolean());
        Assert.False(handles[3].GetProperty("snap").GetBoolean());
        Assert.Equal("position", handles[0].GetProperty("spec").GetProperty("kind").GetString());
        Assert.Equal("freeMove2D", handles[4].GetProperty("spec").GetProperty("kind").GetString());
        Assert.Equal("button3D", handles[12].GetProperty("spec").GetProperty("kind").GetString());

        // Event decoding covers every phase (including Cancelled) and value kind.
        var cancelledJson = Encoding.UTF8.GetBytes(
            """{"id":5,"phase":"cancelled","value":{"kind":"position2D","value":[1.5,-2.0]},"""
                + """ "modifiers":{"shift":true}}"""
        );
        var decoded = EditorToolHost.DecodeHandleEvent(cancelledJson);
        Assert.Equal(5UL, decoded.Id);
        Assert.Equal(ToolHandlePhase.Cancelled, decoded.Phase);
        Assert.Equal(new ToolHandleValue.Position2D(new Vector2(1.5f, -2.0f)), decoded.Value);
        Assert.Equal(UIActionModifiers.Shift, decoded.Modifiers);

        var boundsJson = Encoding.UTF8.GetBytes(
            """{"id":10,"phase":"changed","value":{"kind":"bounds2D","min":[-1,-2],"max":[3,4]},"""
                + """ "modifiers":{}}"""
        );
        var boundsEvent = EditorToolHost.DecodeHandleEvent(boundsJson);
        Assert.Equal(
            new ToolHandleValue.Bounds2D(Rect.FromMinMax(new Vector2(-1, -2), new Vector2(3, 4))),
            boundsEvent.Value
        );
    }

    private static object Target(string node, bool selected, float[] position, object fields) =>
        new
        {
            node,
            selected,
            position,
            rotation = new[] { 0f, 0f, 0f, 1f },
            scale = new[] { 1f, 1f, 1f },
            fields,
        };

    [Fact]
    public void GizmoTarget_UntypedReadsAuthoredTypesAndNestedPaths()
    {
        var drawer = new GizmoDrawerEntry(
            Acacia.Editor.Inspection.ComponentTypes.Camera3DKey,
            "Fixture",
            "DrawCamera",
            GizmoType.Selected,
            GizmoDrawers.Bind(
                (GizmoTarget target, GizmoType type) =>
                {
                    float near = target.Get<float>("near");
                    var tint = target.Get<Color>("tint");
                    var offset = target.Get<Vector3>("offset");
                    var linked = target.Get<Acacia.Editor.World.NodeRef>("linked");
                    int count = target.Get<int>("settings.Count");
                    if (type == GizmoType.Selected && linked == new Acacia.Editor.World.NodeRef("node-9") && count == 3)
                    {
                        EditorGizmos.WireSphere(target.Position + offset, near, tint);
                    }
                }
            )
        );
        var missingDrawer = new GizmoDrawerEntry(
            Acacia.Editor.Inspection.ComponentTypes.Camera3DKey,
            "Fixture",
            "DrawMissing",
            GizmoType.Selected,
            GizmoDrawers.Bind(
                (GizmoTarget target, GizmoType _) =>
                {
                    target.Get<float>("absent");
                }
            )
        );
        var request = new
        {
            component = Acacia.Editor.Inspection.ComponentTypes.Camera3DKey,
            targets = new[]
            {
                Target(
                    "cam-1",
                    selected: true,
                    new[] { 1f, 2f, 3f },
                    new
                    {
                        near = 0.5f,
                        tint = new[] { 0.25f, 0.5f, 0.75f, 1f },
                        offset = new[] { 2f, 0f, 0f },
                        linked = "node-9",
                        settings = new { Count = 3 },
                    }
                ),
            },
            runs = new[]
            {
                new
                {
                    typeName = "Fixture",
                    method = "DrawCamera",
                    targets = new[] { 0 },
                },
                new
                {
                    typeName = "Fixture",
                    method = "DrawMissing",
                    targets = new[] { 0 },
                },
            },
        };
        using var result = JsonDocument.Parse(
            GizmoDrawers.Draw(new[] { drawer, missingDrawer }, JsonSerializer.SerializeToUtf8Bytes(request))
        );

        Assert.Equal(
            """[{"kind":"wireSphere","color":[0.25,0.5,0.75,1],"center":[3,2,3],"radius":0.5}]""",
            result.RootElement.GetProperty("shapes").GetRawText()
        );
        Assert.Equal(
            new[]
            {
                "Gizmo drawer 'Fixture.DrawMissing' failed on node 'cam-1': KeyNotFoundException: "
                    + "Node 'cam-1' has no authored value for field 'absent'.",
            },
            result.RootElement.GetProperty("errors").EnumerateArray().Select(error => error.GetString())
        );
    }
}
