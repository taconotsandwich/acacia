using System.Numerics;
using Acacia.Engine.Navigation2D;
using Xunit;

namespace Acacia.Engine.Tests;

public class NavMeshBuilder2DTests
{
    private static readonly Vector2[] Room = [Vector2.Zero, new(12f, 0f), new(12f, 12f), new(0f, 12f)];

    [Fact]
    public void Outline_CopiesInputAndOutputAndRejectsNonFinitePoints()
    {
        var surface = new NavMeshSurface2D(default);
        Vector2[] input = [Vector2.Zero, Vector2.UnitX, Vector2.UnitY];
        surface.Outline = input;
        input[0] = Vector2.One;
        Assert.Equal(Vector2.Zero, surface.Outline[0]);
        Vector2[] output = surface.Outline;
        output[1] = Vector2.One;
        Assert.Equal(Vector2.UnitX, surface.Outline[1]);
        Assert.Throws<ArgumentNullException>(() => surface.Outline = null!);
        Assert.Throws<ArgumentOutOfRangeException>(() => surface.Outline = [new(float.NaN, 0f)]);
    }

    [Fact]
    public void Builder_ValidatesInputsAndEveryDisposedOperation()
    {
        Assert.Equal((byte)6, NavMeshBakeSettings2D.Default.MaxVertsPerPoly);
        var builder = new NavMeshBuilder2D();
        Assert.Throws<ArgumentException>(() => builder.AddOutline([]));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.AddOutline(Room, 64));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.AddOutline([Vector2.Zero, Vector2.One, new(float.NaN, 1f)]));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.AddObstacleCircle(Vector2.Zero, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.AddObstacleBox(Vector2.Zero, Vector2.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.AddObstacleBox(Vector2.Zero, Vector2.One, float.NaN));
        Assert.Throws<ArgumentException>(() => builder.AddObstaclePolygon([Vector2.Zero, Vector2.One]));
        Assert.Throws<ArgumentException>(() => builder.AddObstaclePolyline([Vector2.Zero]));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.Bake(-1, NavMeshBakeSettings2D.Default));
        Assert.Throws<ArgumentOutOfRangeException>(() => builder.Bake(0, default));
        builder.Dispose();
        builder.Dispose();
        Assert.Throws<ObjectDisposedException>(() => builder.AddOutline(Room));
        Assert.Throws<ObjectDisposedException>(() => builder.AddObstacleCircle(Vector2.Zero, 1f));
        Assert.Throws<ObjectDisposedException>(() => builder.AddObstacleBox(Vector2.Zero, Vector2.One));
        Assert.Throws<ObjectDisposedException>(() => builder.AddObstaclePolygon(Room));
        Assert.Throws<ObjectDisposedException>(() => builder.AddObstaclePolyline(Room));
        Assert.Throws<ObjectDisposedException>(() => builder.AddSources(default));
        Assert.Throws<ObjectDisposedException>(() => builder.Bake(0, NavMeshBakeSettings2D.Default));
        Assert.Throws<ObjectDisposedException>(() => builder.Clear());
    }

    [Fact]
    public void Bake_LoadsAnXYMeshWithHolesAndClearDropsAllInputs()
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            using var builder = new NavMeshBuilder2D();
            var root = new EntityRef(NativeMethods.acacia_entity_create());
            builder.AddSources(root);
            builder.AddOutline(Room);
            builder.AddObstacleCircle(new(3f, 3f), 1f);
            builder.AddObstacleBox(new(9f, 3f), Vector2.One, 0.2f);
            builder.AddObstaclePolygon([new(8f, 8f), new(10f, 8f), new(10f, 10f), new(8f, 10f)]);
            builder.AddObstaclePolyline([new(6f, 0f), new(6f, 12f)]);
            builder.Bake(0, new NavMeshBakeSettings2D { MaxVertsPerPoly = 3 });
            Assert.True(NavigationWorld2D.SamplePosition(new(1f, 1f), 0f, out _));
            Assert.False(NavigationWorld2D.SamplePosition(new(3f, 3f), 0f, out _));
            Assert.False(NavigationWorld2D.SamplePosition(new(9f, 3f), 0f, out _));
            Assert.False(NavigationWorld2D.SamplePosition(new(9f, 9f), 0f, out _));
            Assert.False(NavigationWorld2D.IsReachable(new(1f, 6f), new(11f, 6f)));
            Assert.Throws<InvalidOperationException>(() => NavigationWorld2D.BakeScene());
            Assert.True(NavigationWorld2D.SamplePosition(new(1f, 1f), 0f, out _));
            builder.Clear();
            Assert.Throws<InvalidOperationException>(() => builder.Bake(0, NavMeshBakeSettings2D.Default));
            builder.AddOutline(Room);
            builder.Bake(0, NavMeshBakeSettings2D.Default);
            Assert.True(NavigationWorld2D.IsReachable(new(1f, 6f), new(11f, 6f)));
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
