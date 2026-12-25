using System.Numerics;
using System.Reflection;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap;
using Xunit;
using TileCell2D = Acacia.Engine.Tilemap2D.TileCell2D;
using TilemapComponent = Acacia.Engine.Tilemap2D.Tilemap2D;
using TilemapProjection = Acacia.Engine.Tilemap2D.TilemapProjection;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed Tilemap2D surface. The unit-test host has no world, so these
/// cover the API shape and the validation that runs before the native call;
/// the cell reads, writes and conversions through a live world are covered by
/// the Rust FFI tests in <c>crates/acacia-tilemap2d-ffi/tests/integration/ffi.rs</c>.
/// </summary>
public class Tilemap2DApiTests
{
    private static TilemapComponent Detached() => new(new Entity(1));

    private static Type[] ParameterTypes(string name) =>
        typeof(TilemapComponent)
            .GetMethod(name, BindingFlags.Public | BindingFlags.Instance)!
            .GetParameters()
            .Select(parameter => parameter.ParameterType)
            .ToArray();

    [Fact]
    public void CellsAreAddressedByVector2Int()
    {
        Assert.Equal(new[] { typeof(Vector2Int) }, ParameterTypes(nameof(TilemapComponent.GetTile)));
        Assert.Equal(
            new[] { typeof(Vector2Int), typeof(TileCell2D) },
            ParameterTypes(nameof(TilemapComponent.SetTile))
        );
        Assert.Equal(
            typeof(TileCell2D),
            typeof(TilemapComponent).GetMethod(nameof(TilemapComponent.GetTile))!.ReturnType
        );
        Assert.Equal(new[] { typeof(Vector2Int) }, ParameterTypes(nameof(TilemapComponent.CellHasCollision)));
        Assert.Equal(new[] { typeof(Vector2Int) }, ParameterTypes(nameof(TilemapComponent.CellHasNavigation)));
        Assert.Equal(new[] { typeof(Vector2Int) }, ParameterTypes(nameof(TilemapComponent.TileToWorld)));
        Assert.Equal(new[] { typeof(Vector2) }, ParameterTypes(nameof(TilemapComponent.WorldToTile)));
        Assert.Equal(
            typeof(Vector2Int),
            typeof(TilemapComponent).GetMethod(nameof(TilemapComponent.WorldToTile))!.ReturnType
        );
        Assert.Equal(new[] { typeof(Vector2Int) }, ParameterTypes(nameof(TilemapComponent.TileToLocal)));
        Assert.Equal(
            typeof(Vector2),
            typeof(TilemapComponent).GetMethod(nameof(TilemapComponent.TileToLocal))!.ReturnType
        );
        Assert.Equal(new[] { typeof(Vector2) }, ParameterTypes(nameof(TilemapComponent.LocalToTile)));
        Assert.Equal(
            typeof(Vector2Int),
            typeof(TilemapComponent).GetMethod(nameof(TilemapComponent.LocalToTile))!.ReturnType
        );
    }

    [Fact]
    public void TintsAreAPaletteIndexPerCellAPaletteAndALayerColor()
    {
        Assert.Equal(new[] { typeof(Vector2Int) }, ParameterTypes(nameof(TilemapComponent.GetTint)));
        Assert.Equal(typeof(byte), typeof(TilemapComponent).GetMethod(nameof(TilemapComponent.GetTint))!.ReturnType);
        Assert.Equal(new[] { typeof(Vector2Int), typeof(byte) }, ParameterTypes(nameof(TilemapComponent.SetTint)));

        PropertyInfo color = typeof(TilemapComponent).GetProperty(nameof(TilemapComponent.Color))!;
        Assert.Equal(typeof(Color), color.PropertyType);
        Assert.True(color.CanWrite);
        PropertyInfo palette = typeof(TilemapComponent).GetProperty(nameof(TilemapComponent.TintPalette))!;
        Assert.Equal(typeof(Color[]), palette.PropertyType);
        Assert.True(palette.CanWrite);
    }

    [Fact]
    public void TintPaletteRejectsNullBeforeNativeCall()
    {
        TilemapComponent tilemap = Detached();
        Assert.Throws<ArgumentNullException>(() => tilemap.TintPalette = null!);
    }

    [Fact]
    public void CellBoundsAreARectIntThatResizeBoundsSets()
    {
        PropertyInfo bounds = typeof(TilemapComponent).GetProperty(nameof(TilemapComponent.CellBounds))!;
        Assert.Equal(typeof(RectInt), bounds.PropertyType);
        Assert.False(bounds.CanWrite);
        Assert.Equal(new[] { typeof(RectInt) }, ParameterTypes(nameof(TilemapComponent.ResizeBounds)));
    }

    [Fact]
    public void LayoutSettingsAreReadWriteAndMatchTheNativeCodes()
    {
        foreach (
            (string name, Type type) in new[]
            {
                (nameof(TilemapComponent.Projection), typeof(TilemapProjection)),
                (nameof(TilemapComponent.StaggerAxis), typeof(TilemapStaggerAxis)),
                (nameof(TilemapComponent.StaggerIndex), typeof(TilemapStaggerIndex)),
                (nameof(TilemapComponent.HexSideLength), typeof(uint)),
            }
        )
        {
            PropertyInfo property = typeof(TilemapComponent).GetProperty(name)!;
            Assert.Equal(type, property.PropertyType);
            Assert.True(property.CanRead && property.CanWrite, name);
        }
        Assert.Equal((byte)2, (byte)TilemapProjection.Staggered);
        Assert.Equal((byte)3, (byte)TilemapProjection.Hexagonal);
        Assert.Equal((byte)0, (byte)TilemapStaggerAxis.X);
        Assert.Equal((byte)1, (byte)TilemapStaggerAxis.Y);
        Assert.Equal((byte)0, (byte)TilemapStaggerIndex.Odd);
        Assert.Equal((byte)1, (byte)TilemapStaggerIndex.Even);
    }

    [Fact]
    public void NeighborsFillAListOfCells()
    {
        Assert.Equal(
            new[] { typeof(Vector2Int), typeof(List<Vector2Int>) },
            ParameterTypes(nameof(TilemapComponent.Neighbors))
        );
        Assert.Throws<ArgumentNullException>(() => Detached().Neighbors(Vector2Int.Zero, null!));
    }

    [Fact]
    public void CompressBoundsTakesNoArguments()
    {
        MethodInfo compress = typeof(TilemapComponent).GetMethod(nameof(TilemapComponent.CompressBounds))!;
        Assert.Empty(compress.GetParameters());
        Assert.Equal(typeof(void), compress.ReturnType);
    }

    [Fact]
    public void CellCallsRejectInvalidArgumentsBeforeNativeCall()
    {
        TilemapComponent tilemap = Detached();

        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.TileHasNavigation(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.WorldToTile(new Vector2(float.NaN, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.WorldToTile(new Vector2(0f, float.PositiveInfinity)));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.LocalToTile(new Vector2(float.NaN, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.Projection = (TilemapProjection)4);
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.StaggerAxis = (TilemapStaggerAxis)2);
        Assert.Throws<ArgumentOutOfRangeException>(() => tilemap.StaggerIndex = (TilemapStaggerIndex)2);
    }

    [Fact]
    public void WorldConversionsCommitPendingTransformWrites()
    {
        TilemapComponent tilemap = Detached();

        PendingTransformWrites.AssertCommittedBy(
            tilemap.Entity,
            () => tilemap.WorldToTile(Vector2.One),
            () => tilemap.TileToWorld(Vector2Int.One)
        );
    }

    [Fact]
    public void NavigationQueriesReportAMissingNativeComponent()
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var tilemap = new TilemapComponent(NativeMethods.acacia_entity_create());
            Assert.Throws<InvalidOperationException>(() => tilemap.TileHasNavigation(0));
            Assert.Throws<InvalidOperationException>(() => tilemap.CellHasNavigation(new Vector2Int(-3, 2)));
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
