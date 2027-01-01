using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Tilemap2D;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap2D;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

[Collection(TilemapBrushCollection.Name)]
public sealed class Tilemap2DToolTests
{
    [Fact]
    public void SetTileGrid256x256BatchesIntoOneHostQueryAndRoundTrips()
    {
        using var fixture = new Fixture();
        fixture.TileDataQueries = 0;
        using var grid = new TileData2D();
        for (int y = 0; y < 256; y++)
        for (int x = 0; x < 256; x++)
            grid.SetTile(new(x, y), new TileCell2D((x + y) & 3));
        Assert.Equal(1, fixture.TileDataQueries);
        byte[] gridBytes = grid.ToBytes();
        Assert.Equal(2, fixture.TileDataQueries);
        Assert.Equal(new RectInt(Vector2Int.Zero, new(256, 256)), grid.CellBounds);
        Assert.Equal(new TileCell2D(2), grid.GetTile(new(255, 255)));
        using var decoded = TileData2D.FromBytes(gridBytes);
        Assert.Equal(new RectInt(Vector2Int.Zero, new(256, 256)), decoded.CellBounds);
        Assert.Equal(new TileCell2D(0), decoded.GetTile(Vector2Int.Zero));
        Assert.Equal(new TileCell2D(2), decoded.GetTile(new(255, 255)));
    }

    [Fact]
    public void EditorCodecUsesRustCellsBoundsFlipsTintAndDecode()
    {
        using var fixture = new Fixture();
        using var data = new TileData2D();
        var cell = TileCell2D.Transformed(3, true, false, true) with { Tint = 14 };
        data.SetTile(new(-2, 4), cell);
        data.SetTile(new(1, 0), new TileCell2D(2));
        Assert.Equal(new RectInt(new(-2, 0), new(4, 5)), data.CellBounds);
        Assert.Equal(cell, data.GetTile(new(-2, 4)));
        using var decoded = TileData2D.FromBytes(data.ToBytes());
        Assert.Equal(data.CellBounds, decoded.CellBounds);
        Assert.Equal(cell, decoded.GetTile(new(-2, 4)));
        decoded.ResizeBounds(new(new(0, 0), new(2, 2)));
        Assert.Equal(TileCell2D.Empty, decoded.GetTile(new(-2, 4)));
        Assert.Equal(new TileCell2D(2), decoded.GetTile(new(1, 0)));
        decoded.SetTile(new(1, 0), TileCell2D.Empty);
        decoded.CompressBounds();
        Assert.True(decoded.CellBounds.IsEmpty);
        Assert.Throws<InvalidDataException>(() => TileData2D.FromBytes([1, 2, 3]));
    }

    [Fact]
    public void FlipTintAndModeKeysUpdateOnlyTheActiveBrush()
    {
        using var fixture = new Fixture();
        Assert.Equal(ToolResponse.Ignored, fixture.Tool.Key(new(Key.KeyH, true, UIActionModifiers.None)));
        fixture.Activate();
        var brush = TilemapBrush.Current;
        var transform = Tilemap2DTransform.Current;
        fixture.Tool.Key(new(Key.KeyH, true, UIActionModifiers.None));
        fixture.Tool.Key(new(Key.KeyV, true, UIActionModifiers.None));
        fixture.Tool.Key(new(Key.KeyD, true, UIActionModifiers.None));
        fixture.Tool.Key(new(Key.BracketRight, true, UIActionModifiers.None));
        fixture.Tool.Key(new(Key.BracketRight, true, UIActionModifiers.None));
        fixture.Tool.Key(new(Key.BracketLeft, true, UIActionModifiers.None));
        Assert.True(transform.FlipHorizontal);
        Assert.True(transform.FlipVertical);
        Assert.True(transform.FlipDiagonal);
        Assert.Equal((byte)1, transform.Tint);
        fixture.Tool.Key(new(Key.KeyW, true, UIActionModifiers.None));
        Assert.False(transform.FlipHorizontal);
        Assert.False(transform.FlipVertical);
        Assert.False(transform.FlipDiagonal);
        Assert.Equal((byte)0, transform.Tint);
        fixture.Tool.Key(new(Key.Digit2, true, UIActionModifiers.None));
        Assert.Equal(TilemapPaintMode.Erase, brush.Mode);
        fixture.Tool.Key(new(Key.Digit4, true, UIActionModifiers.None));
        Assert.Equal(TilemapPaintMode.BoxFill, brush.Mode);
        fixture.Tool.Key(new(Key.Digit5, true, UIActionModifiers.None));
        Assert.Equal(TilemapPaintMode.BoxErase, brush.Mode);
        fixture.Tool.Key(new(Key.Digit6, true, UIActionModifiers.None));
        Assert.Equal(TilemapPaintMode.AutoTile, brush.Mode);
        Assert.Throws<ArgumentOutOfRangeException>(() => brush.AutoTileSet = -2);
        Assert.Throws<ArgumentOutOfRangeException>(() => brush.AutoTileTerrain = -2);
    }

    [Fact]
    public void PaletteSearchListsMatchingTilesAndActionsUpdateThe2DBrush()
    {
        using var fixture = new Fixture();
        fixture.Activate();
        Assert.Equal("Stone", Assert.Single(TilemapPaletteOverlay.Filter(fixture.Tool.PaletteTiles, "tOn")).Name);
        var overlay = new TilemapPaletteOverlay();
        var gui = new EditorGui(() => { }, () => { });
        overlay.Create(new Viewport(new("world")));
        overlay.BuildPanelContent(gui);
        Assert.Equal("package://acacia-tilemap-editor/Palette.html", gui.DocumentPath);
        gui.Dispatch(
            ClickEvent("tile", new(UICollectionKeyKind.Integer, 1, string.Empty)),
            nameof(TilemapPaletteOverlay)
        );
        Assert.Equal(1, TilemapBrush.Current.TileId);
        Assert.Equal(1, fixture.Activations);
        gui.Dispatch(ClickEvent("flip-horizontal", null), nameof(TilemapPaletteOverlay));
        gui.Dispatch(ClickEvent("flip-vertical", null), nameof(TilemapPaletteOverlay));
        gui.Dispatch(ClickEvent("flip-diagonal", null), nameof(TilemapPaletteOverlay));
        Assert.True(Tilemap2DTransform.Current.FlipHorizontal);
        Assert.True(Tilemap2DTransform.Current.FlipVertical);
        Assert.True(Tilemap2DTransform.Current.FlipDiagonal);
        gui.Dispatch(ClickEvent("mode-autotile", null), nameof(TilemapPaletteOverlay));
        Assert.Equal(TilemapPaintMode.AutoTile, TilemapBrush.Current.Mode);
        Assert.Equal(0, TilemapBrush.Current.AutoTileSet);
        Assert.Equal(0, TilemapBrush.Current.AutoTileTerrain);
        gui.Dispatch(
            ClickEvent("auto-tile-terrain", new(UICollectionKeyKind.Integer, 1, string.Empty)),
            nameof(TilemapPaletteOverlay)
        );
        Assert.Equal(1, TilemapBrush.Current.AutoTileTerrain);
        overlay.Destroy();
    }

    [Fact]
    public void HexagonalPreviewDrawsSixSidedCellAtWorldOrigin()
    {
        using var fixture = new Fixture
        {
            Projection = "Hexagonal",
            HexSideLength = 16,
            Origin = new(3f, -2f),
        };
        fixture.Activate();
        fixture.Tool.Pointer(
            new(
                ToolPointerPhase.Move,
                ToolPointerButton.None,
                UIActionModifiers.None,
                Vector2.Zero,
                new Ray(new(3f, -2f, 5f), -Vector3.UnitZ),
                Matrix4x4.Identity,
                new(256)
            )
        );
        var draw = new ToolDrawContext(Matrix4x4.Identity, new(256));
        fixture.Tool.Draw(draw);
        using var document = JsonDocument.Parse(draw.ToBytes());
        var shapes = document.RootElement.GetProperty("shapes").EnumerateArray().ToArray();
        Assert.Equal(4, shapes.Count(shape => shape.GetProperty("kind").GetString() == "triangle"));
        Assert.True(shapes.Count(shape => shape.GetProperty("kind").GetString() == "line") >= 6);
        var firstTri = shapes.First(shape => shape.GetProperty("kind").GetString() == "triangle");
        float[] a = firstTri.GetProperty("a").EnumerateArray().Select(v => v.GetSingle()).ToArray();
        Assert.InRange(a[0], 2.5f, 3.5f);
        Assert.InRange(a[1], -2.5f, -1.5f);
        Assert.Equal(0f, a[2], 4);
    }

    [Fact]
    public void HugeBoxFillAndFarPaintStrokeWarnWithoutWriting()
    {
        using var fixture = new Fixture();
        using var reports = new EditorReportCapture();
        fixture.Activate();

        TilemapBrush.Current.Mode = TilemapPaintMode.BoxFill;
        Assert.Equal(
            ToolResponse.Captured,
            fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Down, ToolPointerButton.Primary, 0.1f, 0.1f))
        );
        fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Drag, ToolPointerButton.Primary, 32000f, 32000f));
        fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Up, ToolPointerButton.Primary, 32000f, 32000f));

        TilemapBrush.Current.Mode = TilemapPaintMode.Paint;
        Assert.Equal(
            ToolResponse.Captured,
            fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Down, ToolPointerButton.Primary, 0.1f, 0.1f))
        );
        fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Drag, ToolPointerButton.Primary, 960.1f, 960.1f));
        fixture.Tool.Pointer(PointerAt(ToolPointerPhase.Up, ToolPointerButton.Primary, 960.1f, 960.1f));

        Assert.Equal(0, fixture.Writes);
        Assert.Empty(reports.Errors);
        Assert.Equal(2, reports.Warnings.Count);
        Assert.Contains("4194304", reports.Warnings[0], StringComparison.Ordinal);
        Assert.Contains("4194304", reports.Warnings[1], StringComparison.Ordinal);
    }

    private static ToolPointerEvent PointerAt(ToolPointerPhase phase, ToolPointerButton button, float x, float y) =>
        new(
            phase,
            button,
            UIActionModifiers.None,
            Vector2.Zero,
            new Ray(new(x, y, 5f), -Vector3.UnitZ),
            Matrix4x4.Identity,
            new(256)
        );

    private static UIEvent ClickEvent(string authoredId, UICollectionKey? key) =>
        new(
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
                AuthoredId: authoredId,
                CollectionView: null,
                CollectionKey: key,
                Subject: 0
            )
        );

    private sealed class Fixture : IEditorHostTransport, IDisposable
    {
        private readonly IDisposable _registration;
        private readonly NativeEditorHostTransport _native;
        private readonly IDisposable _scope;
        internal readonly Tilemap2DPaintTool Tool = new();
        internal Vector2 Origin = Vector2.Zero;
        internal string Projection = "Orthogonal";
        internal string StaggerAxis = "Y";
        internal string StaggerIndex = "Odd";
        internal uint HexSideLength;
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
            brush.TileId = 0;
            brush.Mode = TilemapPaintMode.Paint;
            brush.AutoTileSet = -1;
            brush.AutoTileTerrain = -1;
            var transform = Tilemap2DTransform.Current;
            transform.FlipHorizontal = false;
            transform.FlipVertical = false;
            transform.FlipDiagonal = false;
            transform.Tint = 0;
            Tool.Enable();
        }

        internal void Activate() => Tool.Activated();

        public string Dispatch(string requestJson)
        {
            using var request = JsonDocument.Parse(requestJson);
            switch (request.RootElement.GetProperty("api").GetString())
            {
                case RouteIds.EDITOR_SESSION_SELECTION_NODES:
                    return Success(new[] { "tiles2d" });
                case RouteIds.EDITOR_SESSION_SELECTION_ACTIVE:
                    return Success("tiles2d");
                case RouteIds.EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D:
                    return Success(
                        new
                        {
                            position = new[] { Origin.X, Origin.Y },
                            rotation = 0f,
                            scale = new[] { 1f, 1f },
                        }
                    );
                case RouteIds.EDITOR_SESSION_INSPECTOR_GET_COMPONENT_SCHEMAS:
                    return Success(
                        new[]
                        {
                            new
                            {
                                componentType = Tilemap2DValues.Component.StableId,
                                displayName = "Tilemap 2D",
                                source = nameof(InspectorSchemaSource.Generated),
                                allowMultiple = false,
                                properties = Array.Empty<object>(),
                            },
                        }
                    );
                case RouteIds.EDITOR_SESSION_INSPECTOR_GET_VALUE:
                    string name = request.RootElement.GetProperty("arguments").GetProperty("path").GetString()!;
                    return Success(
                        name switch
                        {
                            "Tileset" => Value(new { asset = "00000000-0000-0000-0000-000000000001" }),
                            "TileData" => Value(new { asset = Guid.Empty }),
                            "Projection" => new
                            {
                                kind = nameof(PropertyValueWireKind.Enum),
                                stringValue = Projection,
                                typeName = "TilemapProjection",
                            },
                            "StaggerAxis" => new
                            {
                                kind = nameof(PropertyValueWireKind.Enum),
                                stringValue = StaggerAxis,
                                typeName = "TilemapStaggerAxis",
                            },
                            "StaggerIndex" => new
                            {
                                kind = nameof(PropertyValueWireKind.Enum),
                                stringValue = StaggerIndex,
                                typeName = "TilemapStaggerIndex",
                            },
                            "HexSideLength" => new
                            {
                                kind = nameof(PropertyValueWireKind.UInt),
                                uintValue = HexSideLength,
                            },
                            _ => Value(new { @int = 0 }),
                        }
                    );
                case RouteIds.EDITOR_SESSION_TILESET_GET_TILES:
                    return Success(
                        JsonSerializer.Serialize(
                            new
                            {
                                tiles = new[] { Tile(0, "Grass"), Tile(1, "Stone") },
                                tileSize = new[] { 32, 32 },
                                autoTileSets = new[]
                                {
                                    new
                                    {
                                        index = 0,
                                        name = "Terrain",
                                        mode = "corners",
                                        terrains = new[]
                                        {
                                            new
                                            {
                                                index = 0,
                                                name = "Grass",
                                                color = new[] { 0.2f, 0.8f, 0.3f, 1f },
                                            },
                                            new
                                            {
                                                index = 1,
                                                name = "Stone",
                                                color = new[] { 0.5f, 0.5f, 0.6f, 1f },
                                            },
                                        },
                                    },
                                },
                            }
                        )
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
                preview = AssetId.New().ToString(),
                spriteRect = new float[] { id * 32, 0, 32, 32 },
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
