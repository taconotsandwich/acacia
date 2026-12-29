using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;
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
                + $$"""{"kind":"wireDisc","color":{{ThemeTextRgba}},"center":[1,2,3],"radius":0.5,"normal":[0,0,1]},"""
                + $$"""{"kind":"wireRect","color":{{ThemeTextRgba}},"center":[1,2,3]"""
                + ""","size":[2,1],"rotation":[0,0,0,1]},"""
                + """{"kind":"point","color":[0,0,1,1],"position":[1,2,3]}"""
                + "]",
            result.RootElement.GetProperty("shapes").GetRawText()
        );
        Assert.Empty(result.RootElement.GetProperty("errors").EnumerateArray());
        Assert.Equal(
            "normal",
            Assert.Throws<ArgumentException>(() => EditorGizmos.DrawWireDisc(Vector3.Zero, Vector3.Zero, 1)).ParamName
        );
        Assert.Equal(
            "rotation",
            Assert
                .Throws<ArgumentException>(() => EditorGizmos.DrawWireRect(Vector3.Zero, default, Vector2.One))
                .ParamName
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
            EditorGizmos.DrawBox(center, Quaternion.Identity, Vector3.One);
            EditorGizmos.DrawSphere(center, 1.5f);
            EditorGizmos.DrawArrow(center, center + Vector3.UnitY, 0.25f);
            EditorGizmos.DrawArc(center, Vector3.UnitY, Vector3.UnitX, 1f, MathF.PI);
            EditorGizmos.DrawCapsule(center, Quaternion.Identity, 0.5f, 2f);
            EditorGizmos.DrawCylinder(center, Quaternion.Identity, 0.5f, 2f);
            EditorGizmos.DrawCone(center, Vector3.UnitY, 0.5f, 1f);
            EditorGizmos.DrawPolyline(new[] { center, center + Vector3.UnitX }, closed: true);
            EditorGizmos.DrawCross(center, 1f);
            EditorGizmos.DrawAxes(center, Quaternion.Identity, 1f);
            EditorGizmos.DrawMarker(center, 8f, GizmoMarkerShape.Diamond);
            EditorGizmos.DrawLabel(center, "Tag");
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
        var kinds = result
            .RootElement.GetProperty("shapes")
            .EnumerateArray()
            .Select(e => e.GetProperty("kind").GetString())
            .ToArray();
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
            EditorGizmos.DrawMarker(center);
            foreach (var (shape, _) in allShapes)
            {
                EditorGizmos.DrawMarker(center, 10f, shape, Color.Green);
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
        Assert.Equal(allShapes.Length + 1, shapes.Length);
        Assert.Equal("marker", shapes[0].GetProperty("kind").GetString());
        Assert.Equal("dot", shapes[0].GetProperty("shape").GetString());
        Assert.Equal(8f, shapes[0].GetProperty("sizePx").GetSingle());
        for (int index = 0; index < allShapes.Length; index++)
        {
            var element = shapes[index + 1];
            Assert.Equal("marker", element.GetProperty("kind").GetString());
            Assert.Equal(allShapes[index].Wire, element.GetProperty("shape").GetString());
            Assert.Equal(10f, element.GetProperty("sizePx").GetSingle());
        }
        Assert.Empty(result.RootElement.GetProperty("errors").EnumerateArray());
        Assert.Equal(
            "shape",
            Assert
                .Throws<ArgumentOutOfRangeException>(() =>
                    EditorGizmos.DrawMarker(Vector3.Zero, shape: (GizmoMarkerShape)99)
                )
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
                    EditorGizmos.DrawLine(new Vector3(float.NaN, 0, 0), Vector3.One);
                    break;
                case "infinite":
                    EditorGizmos.DrawWireSphere(Vector3.Zero, float.PositiveInfinity);
                    break;
                case "unlabelled":
                    EditorGizmos.DrawLabel(Vector3.Zero, null!);
                    break;
                case "unshaped":
                    EditorGizmos.DrawMarker(Vector3.Zero, shape: (GizmoMarkerShape)99);
                    break;
                default:
                    EditorGizmos.DrawLine(Vector3.Zero, Vector3.One, Color.Blue);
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
    public void EditorHandles_PositionRadiusAndButtonInteractCleanly()
    {
        var view = Matrix4x4.CreateLookAt(new Vector3(0, 0, 6), Vector3.Zero, Vector3.UnitY);
        var proj = Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 3f, 800f / 600f, 0.1f, 100f);
        var vp = view * proj;
        var vs = new Vector2(800, 600);
        Matrix4x4.Invert(vp, out var inv);

        ToolPointerEvent EventAt(ToolPointerPhase phase, Vector3 world)
        {
            var clip = Vector4.Transform(new Vector4(world, 1f), vp);
            var ndc = new Vector3(clip.X, clip.Y, clip.Z) / clip.W;
            var px = new Vector2((ndc.X + 1f) * 0.5f * vs.X, (1f - ndc.Y) * 0.5f * vs.Y);
            var near4 = Vector4.Transform(new Vector4(ndc.X, ndc.Y, 0f, 1f), inv);
            var far4 = Vector4.Transform(new Vector4(ndc.X, ndc.Y, 1f, 1f), inv);
            var near = new Vector3(near4.X, near4.Y, near4.Z) / near4.W;
            var far = new Vector3(far4.X, far4.Y, far4.Z) / far4.W;
            var ray = new Ray(near, Vector3.Normalize(far - near));
            return new ToolPointerEvent(phase, ToolPointerButton.Primary, ToolModifiers.None, px, ray, vp, vs);
        }

        var handles = new EditorHandles();
        var pos = Vector3.Zero;
        var draw = new Acacia.Editor.Authoring.ToolDrawContext(vp, vs);
        var down = EventAt(ToolPointerPhase.Down, new Vector3(0.3f, 0, 0));
        var start = handles.PositionHandle(1, ref pos, Quaternion.Identity, down, draw);
        Assert.Equal(HandleChange.Started, start.Change);
        Assert.True(start.Active);

        var dragEvent = EventAt(ToolPointerPhase.Drag, new Vector3(1.5f, 0.4f, 0));
        var drag = handles.PositionHandle(1, ref pos, Quaternion.Identity, dragEvent);
        Assert.True(drag.IsChanged);
        Assert.True(MathF.Abs(pos.X - 1.2f) < 0.05f);
        Assert.True(MathF.Abs(pos.Y) < 1e-4f);
        Assert.NotEmpty(draw.ToBytes());

        Assert.True(handles.Button(2, Vector3.Zero, 14f, EventAt(ToolPointerPhase.Down, Vector3.Zero)));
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
                        EditorGizmos.DrawWireSphere(target.Position + offset, near, tint);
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
