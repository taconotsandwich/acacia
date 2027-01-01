using System.Numerics;
using System.Reflection;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Tilemap;
using Acacia.Engine.Tilemap3D;
using Xunit;
using TilemapComponent = Acacia.Engine.Tilemap3D.Tilemap3D;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed Tilemap3D surface. The unit-test host has no world, so these
/// cover the API shape and the validation that runs before the native call;
/// the cell reads, writes, conversions and raycasts through a live world are
/// covered by the Rust FFI tests in
/// <c>crates/acacia-tilemap3d-ffi/tests/integration/tilemap3d_ffi.rs</c>.
/// </summary>
public class Tilemap3DApiTests
{
    private static TilemapComponent Detached() => new(new Entity(1));

    private static Type[] ParameterTypes(string name) =>
        typeof(TilemapComponent)
            .GetMethod(name, BindingFlags.Public | BindingFlags.Instance)!
            .GetParameters()
            .Select(parameter => parameter.ParameterType)
            .ToArray();

    [Fact]
    public void CellsAreAddressedByVector3IntAndReadAsTileCell3D()
    {
        Assert.Equal(new[] { typeof(Vector3Int) }, ParameterTypes(nameof(TilemapComponent.GetTile)));
        Assert.Equal(
            typeof(TileCell3D),
            typeof(TilemapComponent).GetMethod(nameof(TilemapComponent.GetTile))!.ReturnType
        );
        Assert.Equal(
            new[] { typeof(Vector3Int), typeof(int), typeof(CellOrientation) },
            ParameterTypes(nameof(TilemapComponent.SetTile))
        );
        Assert.Equal(
            new[] { typeof(BoundsInt), typeof(int), typeof(CellOrientation) },
            ParameterTypes(nameof(TilemapComponent.BoxFill))
        );
        Assert.Equal(new[] { typeof(Vector3Int) }, ParameterTypes(nameof(TilemapComponent.CellHasCollision)));
        Assert.Equal(new[] { typeof(Vector3Int) }, ParameterTypes(nameof(TilemapComponent.TileToWorld)));
        Assert.Equal(new[] { typeof(Vector3) }, ParameterTypes(nameof(TilemapComponent.WorldToTile)));
        Assert.Equal(new[] { typeof(Vector3Int) }, ParameterTypes(nameof(TilemapComponent.TileToLocal)));
        Assert.Equal(new[] { typeof(Vector3) }, ParameterTypes(nameof(TilemapComponent.LocalToTile)));
    }

    [Fact]
    public void CellBoundsAreABoundsIntThatResizeBoundsSets()
    {
        PropertyInfo bounds = typeof(TilemapComponent).GetProperty(nameof(TilemapComponent.CellBounds))!;
        Assert.Equal(typeof(BoundsInt), bounds.PropertyType);
        Assert.False(bounds.CanWrite);
        Assert.Equal(new[] { typeof(BoundsInt) }, ParameterTypes(nameof(TilemapComponent.ResizeBounds)));
        Assert.Empty(ParameterTypes(nameof(TilemapComponent.CompressBounds)));
        Assert.Empty(ParameterTypes(nameof(TilemapComponent.ClearAllCells)));
    }

    [Fact]
    public void SettingsAreReadWriteProperties()
    {
        foreach (
            var (name, type) in new[]
            {
                (nameof(TilemapComponent.CellSize), typeof(Vector3)),
                (nameof(TilemapComponent.TileAnchor), typeof(Vector3)),
                (nameof(TilemapComponent.ShadowCastingMode), typeof(ShadowCastingMode)),
                (nameof(TilemapComponent.ReceiveShadows), typeof(bool)),
                (nameof(TilemapComponent.CellLayout), typeof(TilemapCellLayout)),
                (nameof(TilemapComponent.StaggerAxis), typeof(TilemapStaggerAxis)),
                (nameof(TilemapComponent.StaggerIndex), typeof(TilemapStaggerIndex)),
                (nameof(TilemapComponent.HexSideLength), typeof(float)),
            }
        )
        {
            PropertyInfo property = typeof(TilemapComponent).GetProperty(name)!;
            Assert.Equal(type, property.PropertyType);
            Assert.True(property.CanRead && property.CanWrite);
        }
    }

    [Fact]
    public void WorldCallsCommitPendingTransformWrites()
    {
        TilemapComponent tilemap = Detached();

        PendingTransformWrites.AssertCommittedBy(
            tilemap.Entity,
            () => tilemap.WorldToTile(Vector3.One),
            () => tilemap.TileToWorld(Vector3Int.One),
            () => tilemap.Raycast(Vector3.Zero, Vector3.UnitX, 1f, out _)
        );
    }

    [Fact]
    public void CallsRejectInvalidArgumentsBeforeNativeCall()
    {
        TilemapComponent tilemap = Detached();
        var cell = new Vector3Int(0, 0, 0);
        var box = new BoundsInt(cell, Vector3Int.One);

        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.ShadowCastingMode = (ShadowCastingMode)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.SetTile(cell, -2));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.BoxFill(box, -2));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.TileHasCollision(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.GetUsedCellsByTile(-1, new List<Vector3Int>()));
        Assert.Throws<ArgumentNullException>(() => tilemap.GetUsedCells(null!));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.WorldToTile(new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            tilemap.LocalToTile(new Vector3(0f, 0f, float.PositiveInfinity))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.CellSize = new Vector3(1f, 0f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.CellSize = new Vector3(1f, float.NaN, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.TileAnchor = new Vector3(float.NegativeInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            tilemap.Raycast(Vector3.Zero, new Vector3(float.NaN), 1f, out _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.Raycast(Vector3.Zero, Vector3.UnitX, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.CellLayout = (TilemapCellLayout)2);
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.StaggerAxis = (TilemapStaggerAxis)2);
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.StaggerIndex = (TilemapStaggerIndex)2);
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.HexSideLength = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.HexSideLength = float.NaN);
        Assert.Throws<ArgumentNullException>(() => tilemap.Neighbors(cell, null!));
    }

    [Fact]
    public void LayoutCodesMatchTheNativeExports()
    {
        Assert.Equal((byte)0, (byte)TilemapCellLayout.Square);
        Assert.Equal((byte)1, (byte)TilemapCellLayout.Hexagonal);
        Assert.Equal(
            new[] { typeof(Vector3Int), typeof(List<Vector3Int>) },
            ParameterTypes(nameof(TilemapComponent.Neighbors))
        );
    }

    [Fact]
    public void AutoTileSurfaceMatchesExpectedSignaturesAndGuardsArguments()
    {
        PropertyInfo seed = typeof(TilemapComponent).GetProperty(nameof(TilemapComponent.AutoTileSeed))!;
        Assert.Equal(typeof(ulong), seed.PropertyType);
        Assert.True(seed.CanRead && seed.CanWrite);

        Assert.Equal(
            new[] { typeof(Vector3Int), typeof(int), typeof(int) },
            ParameterTypes(nameof(TilemapComponent.SetAutoTile))
        );
        Assert.Equal(
            new[] { typeof(ReadOnlySpan<Vector3Int>), typeof(int), typeof(int) },
            ParameterTypes(nameof(TilemapComponent.SetAutoTiles))
        );
        Assert.Equal(new[] { typeof(Vector3Int), typeof(int) }, ParameterTypes(nameof(TilemapComponent.EraseAutoTile)));
        Assert.Equal(
            new[] { typeof(ReadOnlySpan<Vector3Int>), typeof(int) },
            ParameterTypes(nameof(TilemapComponent.EraseAutoTiles))
        );

        TilemapComponent tilemap = Detached();
        var setErr = Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.SetAutoTile(Vector3Int.Zero, -1, 0));
        Assert.Equal("set", setErr.ParamName);
        var terrainErr = Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.SetAutoTile(Vector3Int.Zero, 0, -1));
        Assert.Equal("terrain", terrainErr.ParamName);
        var batchSetErr = Assert.Throws<ArgumentOutOfRangeException>(() =>
            tilemap.SetAutoTiles(new[] { Vector3Int.Zero }, -1, 0)
        );
        Assert.Equal("set", batchSetErr.ParamName);
        var batchTerrainErr = Assert.Throws<ArgumentOutOfRangeException>(() =>
            tilemap.SetAutoTiles(new[] { Vector3Int.Zero }, 0, -1)
        );
        Assert.Equal("terrain", batchTerrainErr.ParamName);
        var eraseErr = Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.EraseAutoTile(Vector3Int.Zero, -1));
        Assert.Equal("set", eraseErr.ParamName);
        var batchEraseErr = Assert.Throws<ArgumentOutOfRangeException>(() =>
            tilemap.EraseAutoTiles(new[] { Vector3Int.Zero }, -1)
        );
        Assert.Equal("set", batchEraseErr.ParamName);
    }

    [Fact]
    public void InstanceAtAnswersWithTheNodeSpawnedForACell()
    {
        Assert.Equal(new[] { typeof(Vector3Int) }, ParameterTypes(nameof(TilemapComponent.InstanceAt)));
        Assert.Equal(typeof(Node), typeof(TilemapComponent).GetMethod(nameof(TilemapComponent.InstanceAt))!.ReturnType);
    }

    [Fact]
    public void InstanceAtReportsAMissingNativeComponent()
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var tilemap = new TilemapComponent(NativeMethods.acacia_entity_create());
            Assert.Throws<InvalidOperationException>(() => tilemap.InstanceAt(Vector3Int.Zero));
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AnUnsetCellIsEmptyAndTileZeroIsNot()
    {
        TileCell3D unset = default;
        Assert.True(unset.IsEmpty);
        Assert.Equal(-1, unset.TileId);
        Assert.Equal(TileCell3D.Empty, unset);
        TileCell3D first = new(0);
        Assert.False(first.IsEmpty);
        Assert.Equal(0, first.TileId);
        Assert.NotEqual(unset, first);
    }
}
