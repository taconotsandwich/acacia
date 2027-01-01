using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Tilemap3D;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap3D;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

[Collection(TilemapBrushCollection.Name)]
public sealed class Tilemap3DToolTests
{
    [Fact]
    public void SetTileGrid256x256BatchesIntoOneHostQueryAndRoundTrips()
    {
        using var fixture = new Fixture();
        fixture.TileDataQueries = 0;
        using var grid = new TileData3D();
        for (int z = 0; z < 256; z++)
        for (int x = 0; x < 256; x++)
            grid.SetTile(new(x, 0, z), (x + z) & 3, CellOrientation.Identity);
        Assert.Equal(1, fixture.TileDataQueries);
        byte[] gridBytes = grid.ToBytes();
        Assert.Equal(2, fixture.TileDataQueries);
        Assert.Equal(new BoundsInt(Vector3Int.Zero, new(256, 1, 256)), grid.CellBounds);
        Assert.Equal(65536, grid.UsedCellCount);
        Assert.Equal(new TileCell3D(2, CellOrientation.Identity), grid.GetTile(new(255, 0, 255)));
        using var decoded = TileData3D.FromBytes(gridBytes);
        Assert.Equal(new BoundsInt(Vector3Int.Zero, new(256, 1, 256)), decoded.CellBounds);
        Assert.Equal(65536, decoded.UsedCellCount);
        Assert.Equal(new TileCell3D(0, CellOrientation.Identity), decoded.GetTile(Vector3Int.Zero));
        Assert.Equal(new TileCell3D(2, CellOrientation.Identity), decoded.GetTile(new(255, 0, 255)));
    }

    [Fact]
    public void EditorCodecUsesRustCellsBoundsOrientationsAndRaycast()
    {
        using var fixture = new Fixture();
        using var data = new TileData3D();
        var orientation = CellOrientation.Identity.RotateX().RotateZ(-1);
        data.SetTile(new(-2, 1, 3), 7, orientation);
        data.BoxFill(new(new(0, 0, 0), new(2, 1, 2)), 8, CellOrientation.Identity);
        Assert.Equal(5, data.UsedCellCount);
        Assert.True(data.Raycast(new(-1.5f, 5, 3.5f), -Vector3.UnitY, Vector3.One, 10, out var hit));
        Assert.Equal(new Vector3Int(-2, 1, 3), hit.Cell);
        Assert.Equal(orientation, hit.Value.Orientation);
        using var decoded = TileData3D.FromBytes(data.ToBytes());
        Assert.Equal(data.CellBounds, decoded.CellBounds);
        Assert.Equal(data.GetTile(hit.Cell), decoded.GetTile(hit.Cell));
        decoded.ResizeBounds(new(Vector3Int.Zero, new(2, 1, 2)));
        decoded.SetTile(Vector3Int.Zero, -1, CellOrientation.Identity);
        decoded.CompressBounds();
        var cells = new List<Vector3Int>();
        decoded.GetUsedCells(cells);
        Assert.Equal(3, cells.Count);
        Assert.Throws<ArgumentOutOfRangeException>(() => data.SetTile(Vector3Int.Zero, -2, default));
        Assert.Throws<InvalidDataException>(() => TileData3D.FromBytes([1, 2, 3]));
    }

    [Fact]
    public void RotateFloorAndModeKeysUpdateOnlyTheActiveBrush()
    {
        using var fixture = new Fixture();
        Assert.Equal(ToolResponse.Ignored, fixture.Tool.Key(new(Key.KeyA, true, UIActionModifiers.None)));
        fixture.Activate();
        var brush = TilemapBrush.Current;
        var transform = Tilemap3DTransform.Current;
        fixture.Tool.Key(new(Key.KeyA, true, UIActionModifiers.None));
        fixture.Tool.Key(new(Key.KeyS, true, UIActionModifiers.Shift));
        fixture.Tool.Key(new(Key.KeyD, true, UIActionModifiers.None));
        Assert.Equal(CellOrientation.Identity.RotateX().RotateY(-1).RotateZ(), transform.Orientation);
        fixture.Tool.Key(new(Key.KeyW, true, UIActionModifiers.None));
        Assert.Equal(CellOrientation.Identity, transform.Orientation);
        fixture.Tool.Key(new(Key.KeyZ, true, UIActionModifiers.None));
        fixture.Tool.Key(new(Key.KeyE, true, UIActionModifiers.None));
        Assert.Equal(CellAxis.PositiveX, transform.FloorAxis);
        Assert.Equal(1, transform.FloorLevel);
        fixture.Tool.Key(new(Key.Digit2, true, UIActionModifiers.None));
        Assert.Equal(TilemapPaintMode.Erase, brush.Mode);
        fixture.Tool.Key(new(Key.Digit4, true, UIActionModifiers.None));
        Assert.Equal(TilemapPaintMode.BoxFill, brush.Mode);
        fixture.Tool.Key(new(Key.Digit5, true, UIActionModifiers.None));
        Assert.Equal(TilemapPaintMode.BoxErase, brush.Mode);
        fixture.Tool.Key(new(Key.Digit6, true, UIActionModifiers.None));
        Assert.Equal(TilemapPaintMode.AutoTile, brush.Mode);
    }

    [Fact]
    public void PaletteSearchListsMatchingTilesAndClickSelectsTheBrush()
    {
        using var fixture = new Fixture();
        fixture.Activate();
        Assert.Equal("Ramp", Assert.Single(TilemapPaletteOverlay.Filter(fixture.Tool.PaletteTiles, "rAm")).Name);
        var overlay = new TilemapPaletteOverlay();
        var gui = new EditorGui(() => { }, () => { });
        overlay.Create(new Viewport(new("world")));
        overlay.BuildPanelContent(gui);
        Assert.Equal("package://acacia-tilemap-editor/Palette.html", gui.DocumentPath);
        gui.Dispatch(
            new UIEvent(
                new UIEventInit(
                    EventType: "click",
                    Target: default,
                    CurrentTarget: default,
                    DispatchPhase: UIDispatchPhase.Target,
                    Bubbles: true,
                    Cancelable: true,
                    Composed: true,
                    IsTrusted: true,
                    Frame: 1,
                    Sequence: 1,
                    Window: 0,
                    Modifiers: UIActionModifiers.None,
                    AuthoredId: "tile",
                    CollectionView: null,
                    CollectionKey: new(UICollectionKeyKind.Integer, 8, string.Empty),
                    Subject: 0
                )
            ),
            nameof(TilemapPaletteOverlay)
        );
        Assert.Equal(8, TilemapBrush.Current.TileId);
        Assert.Equal(1, fixture.Activations);
        overlay.Destroy();
    }

    [Fact]
    public void PaletteOverlayKeepsMountedStateOnPresentAndClearsOnDestroy()
    {
        var overlay = new TilemapPaletteOverlay();
        var gui = new EditorGui(() => { }, () => { });
        overlay.Create(new Viewport(new("world")));
        overlay.BuildPanelContent(gui);
        Assert.False(overlay.IsMounted);
        gui.Present(default, new UIDocumentInstanceId(1), nameof(TilemapPaletteOverlay));
        Assert.True(overlay.IsMounted);
        overlay.Destroy();
        Assert.False(overlay.IsMounted);
    }

    [Fact]
    public void GhostUsesTheTilePartOrientationAndWorldTransform()
    {
        using var fixture = new Fixture();
        fixture.Transform = new(new(3, 4, 5), Quaternion.CreateFromAxisAngle(Vector3.UnitY, 0.7f), new(2, 3, 4));
        fixture.Activate();
        var world = Tilemap3DValues.WorldMatrix(new("tiles"));
        fixture.Tool.Pointer(
            new(
                ToolPointerPhase.Move,
                ToolPointerButton.None,
                UIActionModifiers.None,
                Vector2.Zero,
                new Ray(Vector3.Transform(new(0.25f, 4, 0.25f), world), Vector3.TransformNormal(-Vector3.UnitY, world)),
                Matrix4x4.Identity,
                new(256)
            )
        );
        fixture.Tool.Key(new(Key.KeyS, true, UIActionModifiers.None));
        var draw = new ToolDrawContext(Matrix4x4.Identity, new(256));
        fixture.Tool.Draw(draw);
        using var document = JsonDocument.Parse(draw.ToBytes());
        var ghost = Assert.Single(document.RootElement.GetProperty("shapes").EnumerateArray(), shape =>
            shape.GetProperty("kind").GetString() == "mesh"
        );
        var expected =
            CellOrientation.Identity.RotateY().ToMatrix() * Matrix4x4.CreateTranslation(new Vector3(0.5f)) * world;
        float[] matrix = ghost.GetProperty("world").EnumerateArray().Select(value => value.GetSingle()).ToArray();
        Assert.Equal(expected.M41, matrix[12], 4);
        Assert.Equal(expected.M42, matrix[13], 4);
        Assert.Equal(expected.M43, matrix[14], 4);
        Assert.Equal(expected.M11, matrix[0], 4);
    }

    [Fact]
    public void HugeBoxFillWarnsWithoutWriting()
    {
        using var fixture = new Fixture();
        using var reports = new EditorReportCapture();
        fixture.Activate();

        TilemapBrush.Current.Mode = TilemapPaintMode.BoxFill;
        Assert.Equal(
            ToolResponse.Captured,
            fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Down, ToolPointerButton.Primary, 0.5f, 0.5f))
        );
        fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Drag, ToolPointerButton.Primary, 100000.5f, 100000.5f));
        fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Up, ToolPointerButton.Primary, 100000.5f, 100000.5f));

        Assert.Equal(0, fixture.Writes);
        Assert.Empty(reports.Errors);
        string warning = Assert.Single(reports.Warnings);
        Assert.Contains("4194304", warning, StringComparison.Ordinal);
    }

    private static ToolPointerEvent PointerAt(ToolPointerPhase phase, ToolPointerButton button, float x, float z) =>
        new(
            phase,
            button,
            UIActionModifiers.None,
            Vector2.Zero,
            new Ray(new(x, 10f, z), -Vector3.UnitY),
            Matrix4x4.Identity,
            new(256)
        );

    private sealed class Fixture : IEditorHostTransport, IDisposable
    {
        private readonly IDisposable _registration;
        private readonly NativeEditorHostTransport _native;
        private readonly IDisposable _scope;
        internal readonly Tilemap3DPaintTool Tool = new();
        internal NodePose3D Transform = NodePose3D.Identity;
        internal int Activations;
        internal int TileDataQueries;
        internal int Writes;

        internal Fixture()
        {
            string library =
                OperatingSystem.IsWindows() ? "acacia_editor.dll"
                : OperatingSystem.IsMacOS() ? "libacacia_editor.dylib"
                : "libacacia_editor.so";
            _registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(
                Path.Combine(AppContext.BaseDirectory, library)
            );
            _native = new NativeEditorHostTransport();
            _scope = EditorApi.InstallNativeHost(this);
            var brush = TilemapBrush.Current;
            brush.TileId = 7;
            brush.Mode = TilemapPaintMode.Paint;
            brush.AutoTileSet = -1;
            brush.AutoTileTerrain = -1;
            var transform = Tilemap3DTransform.Current;
            transform.Orientation = CellOrientation.Identity;
            transform.FloorAxis = CellAxis.PositiveY;
            transform.FloorLevel = 0;
            Tool.Enable();
        }

        internal void Activate() => Tool.Activated();

        public string Dispatch(string requestJson)
        {
            using var request = JsonDocument.Parse(requestJson);
            switch (request.RootElement.GetProperty("api").GetString())
            {
                case RouteIds.EDITOR_SESSION_SELECTION_NODES:
                    return Success(new[] { "tiles" });
                case RouteIds.EDITOR_SESSION_SELECTION_ACTIVE:
                    return Success("tiles");
                case RouteIds.EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D:
                    var (position, rotation, scale) = (Transform.Position, Transform.Rotation, Transform.Scale);
                    return Success(
                        new
                        {
                            position = new[] { position.X, position.Y, position.Z },
                            rotation = new[] { rotation.X, rotation.Y, rotation.Z, rotation.W },
                            scale = new[] { scale.X, scale.Y, scale.Z },
                        }
                    );
                case RouteIds.EDITOR_SESSION_INSPECTOR_GET_COMPONENT_SCHEMAS:
                    return Success(
                        new[]
                        {
                            new
                            {
                                componentType = Tilemap3DValues.Component.StableId,
                                displayName = "Tilemap 3D",
                                source = nameof(InspectorSchemaSource.Generated),
                                allowMultiple = false,
                                properties = Array.Empty<object>(),
                            },
                        }
                    );
                case RouteIds.EDITOR_SESSION_INSPECTOR_GET_VALUE:
                    string name = request.RootElement.GetProperty("arguments").GetProperty("path").GetString()!;
                    return Success(
                        name is "Tileset" ? Value(new { asset = "00000000-0000-0000-0000-000000000001" })
                        : name is "TileData" ? Value(new { asset = Guid.Empty })
                        : Value(new { @float = name.StartsWith("CellSize", StringComparison.Ordinal) ? 1 : 0.5 })
                    );
                case RouteIds.EDITOR_SESSION_TILESET_GET_TILES:
                    return Success(
                        JsonSerializer.Serialize(new { tiles = new[] { Tile(7, "Floor"), Tile(8, "Ramp") } })
                    );
                case RouteIds.EDITOR_SESSION_TILEMAP_BRUSH_CHANGED:
                    return Success(null);
                case RouteIds.EDITOR_WINDOW_TOOLS_SET_ACTIVE:
                    Activations++;
                    return Success(null);
                case RouteIds.EDITOR_SESSION_ASSETS_WRITE_BYTES:
                    Writes++;
                    return Success(AssetId.New().ToString());
                case RouteIds.EDITOR_SESSION_TILE_DATA_QUERY:
                    TileDataQueries++;
                    return _native.Dispatch(requestJson);
                default:
                    return _native.Dispatch(requestJson);
            }
        }

        private static string Success(object? value) =>
            JsonSerializer.Serialize(
                new
                {
                    value,
                    error = (object?)null,
                    message = "",
                    refreshHints = Array.Empty<string>(),
                }
            );

        private static object Value(object value) => new { kind = nameof(PropertyValueWireKind.Value), value };

        private static object Tile(int id, string name) =>
            new
            {
                id,
                name,
                preview = Guid.Empty.ToString(),
                parts = new[]
                {
                    new
                    {
                        mesh = AssetId.New().ToString(),
                        material = AssetId.New().ToString(),
                        transform = new float[] { 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1 },
                    },
                },
            };

        public void Dispose()
        {
            Tool.WillBeDeactivated();
            Tool.Disable();
            _scope.Dispose();
            _native.Dispose();
            _registration.Dispose();
        }
    }
}
