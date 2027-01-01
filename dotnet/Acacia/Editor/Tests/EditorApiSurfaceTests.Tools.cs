using System.Numerics;
using System.Text;
using Acacia.Editor.Authoring;
using Acacia.Editor.CompilerServices;
using Acacia.Editor.Viewports;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void ToolBuiltinIcon_RequiresTheEngineDeclarationAssembly(bool engine)
    {
        var assembly = engine ? typeof(EditorDeclarationTable).Assembly : typeof(DeclaredTool).Assembly;
        var table = EditorDeclarationTable.Read(assembly, null)!;
        table.Tool(
            new EditorToolDescriptor(
                "acacia.tests.builtin-icon",
                "Shape",
                EditorTargetDimensions.D2,
                "builtin:shape-edit",
                0
            ),
            () => new UndeclaredTool()
        );
        using var scope = EditorApi.InstallNativeHost(new RecordingTransport());
        if (engine)
        {
            table.Register();
            Assert.Equal(
                "builtin:shape-edit",
                Assert.Single(EditorToolRegistry.GetAll(), tool => tool.Id == "acacia.tests.builtin-icon").Icon
            );
        }
        else
        {
            Assert.Contains("assets/", Assert.Throws<ArgumentException>(() => table.Register()).Message);
        }
    }

    [Fact]
    public void ToolDrawContext_WritesEachShapeAndMeasuresPixels()
    {
        // Scale 2 then move half a unit along x, column-major as the native editor sends it.
        var (viewProjection, size) = ToolDrawContext.ReadView(
            Encoding.UTF8.GetBytes("""{"viewProjection":[2,0,0,0,0,2,0,0,0,0,1,0,0.5,0,0,1],"size":[4,4]}""")
        );
        var draw = new ToolDrawContext(viewProjection, size);
        Assert.Equal(0.25f, draw.PixelsToWorld(Vector3.Zero), 5);

        var mesh = new Acacia.Engine.AssetRef<Acacia.Engine.Rendering3D.MeshAsset>(
            Acacia.Engine.AssetId.Parse("00000000-0000-0000-0000-000000000007")
        );
        draw.Triangle(Vector3.Zero, Vector3.UnitX, Vector3.UnitY, Color.Red, GizmoDepthMode.DepthTested);
        draw.WireBox(Vector3.Zero, Vector3.One, Color.Red);
        draw.Line(Vector3.Zero, Vector3.UnitX, Color.Red, GizmoDepthMode.Occluded(0.5f));
        draw.Mesh(mesh, Matrix4x4.CreateTranslation(1f, 2f, 3f), Color.Red);
        draw.ScreenSquare(Vector3.Zero, 8f, Color.Red);
        draw.ScreenDisc(Vector3.Zero, 6f, Color.Red);
        Assert.Throws<ArgumentOutOfRangeException>(() => draw.ScreenSquare(Vector3.Zero, -1f, Color.Red));
        Assert.Throws<ArgumentException>(() => draw.Line(new Vector3(float.NaN), Vector3.Zero, Color.Red));
        Assert.Throws<ArgumentException>(() => draw.Mesh(default, Matrix4x4.Identity, Color.Red));

        Assert.Equal(
            """{"shapes":["""
                + """{"kind":"triangle","a":[0,0,0],"b":[1,0,0],"c":[0,1,0],"color":"""
                + """[1,0,0,1],"depthMode":"depthTested"},"""
                + """{"kind":"wireBox","center":[0,0,0],"size":[1,1,1],"color":[1,0,0,1],"depthMode":"overlay"},"""
                + """{"kind":"line","from":[0,0,0],"to":[1,0,0],"color":[1,0,0,1],"depthMode":{"occluded":0.5}},"""
                + """{"kind":"mesh","mesh":"00000000-0000-0000-0000-00000000000"""
                + """7","world":[1,0,0,0,0,1,0,0,0,0,1,0,1,2,3,1],"tint":[1,0,0,1]},"""
                + """{"kind":"screenSquare","at":[0,0,0],"pixels":8,"color":[1,0,0,1]},"""
                + """{"kind":"screenDisc","at":[0,0,0],"pixels":6,"color":[1,0,0,1]}"""
                + """],"handles":[]}""",
            Encoding.UTF8.GetString(draw.ToBytes())
        );
    }

    [Fact]
    public void NativeEditorHost_MapsActiveToolValueAndArguments()
    {
        var transport = new RecordingTransport { ResponseJson = HostSuccessString("move") };
        using (EditorApi.InstallNativeHost(transport))
        {
            var viewport = new Viewport(new ViewportId("world"));
            Assert.Equal(ViewportTool.Move, viewport.ActiveTool);
            viewport.ActiveTool = ViewportTool.Scale;
        }

        Assert.Equal(2, transport.RequestJsons.Count);
        using var get = System.Text.Json.JsonDocument.Parse(transport.RequestJsons[0]);
        using var set = System.Text.Json.JsonDocument.Parse(transport.RequestJsons[1]);
        Assert.Equal("world", get.RootElement.GetProperty("arguments").GetProperty("id").GetString());
        Assert.False(get.RootElement.GetProperty("arguments").TryGetProperty("value", out _));
        Assert.Equal("scale", set.RootElement.GetProperty("arguments").GetProperty("value").GetString());
    }

    [Fact]
    public void StartupSession_DeclaresToolsFromTheGeneratedTable()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(DeclaredTool).Assembly.Location }
        );

        var tool = Assert.Single(session.Declarations.Tools, tool => tool.Id == DeclaredTool.Id);
        Assert.Equal("Declared", tool.DisplayName);
        Assert.Equal(new[] { "3d" }, tool.Dimensions);
        Assert.Equal("assets/icons/declared.png", tool.Icon);
        Assert.Equal(4, tool.Order);
        Assert.Equal("acacia.render3d.Camera3D", tool.ComponentTarget);
    }

    [Fact]
    public void EditorTools_SetActive_RoutesTheToolId()
    {
        var host = new RecordingHost();
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorToolRegistry.SetActive<DeclaredTool>();
            EditorToolRegistry.SetActive(ViewportTool.Move);
            Assert.Throws<ArgumentException>(() => EditorToolRegistry.SetActive<UndeclaredTool>());
        }

        Assert.Equal(
            new object?[] { DeclaredTool.Id, "move" },
            host.Calls.Where(call => call.Api == RouteIds.EDITOR_WINDOW_TOOLS_SET_ACTIVE)
                .Select(call => call.Arguments["tool"])
        );
    }

    [Fact]
    public void EditorToolHost_RunsOnlyTheActiveToolsCallbacks()
    {
        var log = new List<string>();
        var tools = new EditorToolHost();
        tools.Enable(
            new[]
            {
                Entry("a", () => new LoggingTool("a", log)),
                Entry("b", () => new LoggingTool("b", log) { Available = false }),
                Entry("throws", () => new LoggingTool("throws", log) { ThrowOnActivated = true }),
                Entry("broken", () => throw new InvalidOperationException("broken tool")),
            }
        );
        var down = new ToolPointerEvent(
            ToolPointerPhase.Down,
            ToolPointerButton.Primary,
            UIActionModifiers.Shift,
            Vector2.One,
            new Ray(Vector3.Zero, Vector3.UnitZ),
            Matrix4x4.Identity,
            new Vector2(256)
        );

        Assert.Equal(ToolResponse.Ignored, tools.Pointer(down));
        Assert.True(tools.Activate("a"));
        Assert.Equal(ToolResponse.Captured, tools.Pointer(down));
        Assert.Equal(ToolResponse.Handled, tools.Key("Space", true, UIActionModifiers.None));
        Assert.Equal(ToolResponse.Ignored, tools.Key("NotAKey", true, UIActionModifiers.None));
        Assert.Equal(ToolResponse.Ignored, tools.Key("1", true, UIActionModifiers.None));
        Assert.Equal(ToolResponse.Ignored, tools.Key("9999", true, UIActionModifiers.None));
        Assert.Equal(
            """{"shapes":[{"kind":"line","from":[0,0,0],"to":[1,2,3],"color":[1,0,0,1],"depthMode":"overlay"}],"""
                + "\"handles\":[]}",
            Encoding.UTF8.GetString(tools.Draw(Matrix4x4.Identity, Vector2.One))
        );

        Assert.False(tools.Activate("b"));
        Assert.Equal(ToolResponse.Ignored, tools.Pointer(down));
        Assert.Equal(
            """{"shapes":[],"handles":[]}""",
            Encoding.UTF8.GetString(tools.Draw(Matrix4x4.Identity, Vector2.One))
        );
        Assert.Throws<InvalidOperationException>(() => tools.Activate("broken"));
        Assert.Throws<InvalidOperationException>(() => tools.Activate("throws"));
        Assert.Equal(ToolResponse.Ignored, tools.Pointer(down));
        Assert.True(tools.Activate("a"));
        Assert.True(tools.Activate(string.Empty));
        Assert.True(tools.Activate("a"));
        tools.Disable();
        Assert.Throws<InvalidOperationException>(() => tools.Activate("a"));

        Assert.Equal(
            new[]
            {
                "a:enable",
                "b:enable",
                "throws:enable",
                "a:available",
                "a:activated",
                "a:Down:Shift",
                "a:key:Space:True",
                "a:draw",
                "a:deactivated",
                "b:available",
                "throws:available",
                "throws:activated",
                "a:available",
                "a:activated",
                "a:deactivated",
                "a:available",
                "a:activated",
                "a:deactivated",
                "a:disable",
                "b:disable",
                "throws:disable",
            },
            log
        );
    }

    private static EditorToolEntry Entry(string id, Func<EditorTool> create) =>
        new(new EditorToolDescriptor(id, id, EditorTargetDimensions.All, "assets/icons/tool.png", 0), create);

    private sealed class LoggingTool : EditorTool
    {
        private readonly string _name;
        private readonly List<string> _log;

        public LoggingTool(string name, List<string> log)
        {
            _name = name;
            _log = log;
        }

        public bool Available { get; init; } = true;

        public bool ThrowOnActivated { get; init; }

        protected override bool IsAvailable()
        {
            _log.Add(_name + ":available");
            return Available;
        }

        protected override void OnEnable() => _log.Add(_name + ":enable");

        protected override void OnActivated()
        {
            _log.Add(_name + ":activated");
            if (ThrowOnActivated)
            {
                throw new InvalidOperationException("activation failed");
            }
        }

        protected override ToolResponse OnPointer(in ToolPointerEvent e)
        {
            _log.Add($"{_name}:{e.Phase}:{e.Modifiers}");
            return ToolResponse.Captured;
        }

        protected override ToolResponse OnKey(in ToolKeyEvent e)
        {
            _log.Add($"{_name}:key:{e.Key}:{e.Pressed}");
            return ToolResponse.Handled;
        }

        protected override void OnDraw(ToolDrawContext draw)
        {
            _log.Add(_name + ":draw");
            draw.Line(Vector3.Zero, new Vector3(1f, 2f, 3f), Color.Red);
        }

        protected override void OnWillBeDeactivated() => _log.Add(_name + ":deactivated");

        protected override void OnDisable() => _log.Add(_name + ":disable");
    }
}
