using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation2D;
using Acacia.Engine.Navigation3D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// C# binding-side smoke tests for the navigation API. The behavioural
/// guarantees for the pathfind / sample / area-cost surface live in the
/// Rust crate's ffi tests (`acacia-scripting-ffi::ffi::navigation::tests`);
/// these tests check that the managed wrappers compile, marshal correctly,
/// and respect the empty/zero defaults when the native runtime is not loaded.
/// </summary>
public class NavMeshTests
{
    [Fact]
    public void FfiNavMeshHit3D_Layout_Is_36_Bytes()
    {
        Assert.Equal(36, Marshal.SizeOf<FfiNavMeshHit3D>());
    }

    [Fact]
    public void FfiNavMeshHit3D_Position_Offset_Is_0()
    {
        Assert.Equal(0, Marshal.OffsetOf<FfiNavMeshHit3D>("Position").ToInt32());
    }

    [Fact]
    public void FfiNavMeshHit3D_Distance_Offset_Is_24()
    {
        Assert.Equal(24, Marshal.OffsetOf<FfiNavMeshHit3D>("Distance").ToInt32());
    }

    [Fact]
    public void FfiNavMeshHit2D_Layout_Matches_The_Native_Struct()
    {
        Assert.Equal(28, Marshal.SizeOf<FfiNavMeshHit2D>());
        Assert.Equal(0, Marshal.OffsetOf<FfiNavMeshHit2D>("Position").ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiNavMeshHit2D>("Normal").ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiNavMeshHit2D>("Distance").ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiNavMeshHit2D>("PolygonIndex").ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiNavMeshHit2D>("Area").ToInt32());
    }

    [Fact]
    public void NavMeshHit2D_Constructor_Roundtrip()
    {
        var hit = new NavMeshHit2D(new Vector2(1, 2), Vector2.UnitY, 4.5f, 3u, new NavAreaId(7));
        Assert.Equal(new Vector2(1, 2), hit.Position);
        Assert.Equal(Vector2.UnitY, hit.Normal);
        Assert.Equal(4.5f, hit.Distance);
        Assert.Equal(3u, hit.PolygonIndex);
        Assert.Equal(new NavAreaId(7), hit.Area);
    }

    [Fact]
    public void NavPath3D_Empty_Has_No_Waypoints()
    {
        var p = NavPath3D.Empty;
        Assert.True(p.IsEmpty);
        Assert.True(p.Waypoints.IsEmpty);
        Assert.Equal(0f, p.TotalLength);
        Assert.False(p.IsComplete);
    }

    [Fact]
    public void NavMeshHit3D_Constructor_Roundtrip()
    {
        var hit = new NavMeshHit3D(new Vector3(1, 2, 3), Vector3.UnitY, 4.5f, 12u, new NavAreaId(7));
        Assert.Equal(new Vector3(1, 2, 3), hit.Position);
        Assert.Equal(Vector3.UnitY, hit.Normal);
        Assert.Equal(4.5f, hit.Distance);
        Assert.Equal(12u, hit.PolygonIndex);
        Assert.Equal(new NavAreaId(7), hit.Area);
    }

    [Fact]
    public void OffMeshLinkData_Constructor_Roundtrip()
    {
        var link = new OffMeshLinkData(
            new Vector3(1, 2, 3),
            new Vector3(4, 5, 6),
            bidirectional: true,
            area: new NavAreaId(3),
            width: 0.75f,
            tag: "Jump"
        );
        Assert.Equal(new Vector3(1, 2, 3), link.Start);
        Assert.Equal(new Vector3(4, 5, 6), link.End);
        Assert.True(link.Bidirectional);
        Assert.Equal(new NavAreaId(3), link.Area);
        Assert.Equal(0.75f, link.Width);
        Assert.Equal("Jump", link.Tag);
    }

    [Fact]
    public void Shapes_Read_Their_Own_Dimensions_And_Default_To_A_Box()
    {
        Assert.Equal(ObstacleShape2D.Box(new Vector2(0.5f, 0.5f)), default);
        Assert.Equal(new Vector2(0.5f, 0.5f), default(ObstacleShape2D).HalfExtents);
        Assert.Equal(ObstacleShape2D.Default.GetHashCode(), ObstacleShape2D.Box(new Vector2(0.5f, 0.5f)).GetHashCode());
        Assert.Throws<InvalidOperationException>(() => _ = default(ObstacleShape2D).Radius);
        var circle = ObstacleShape2D.Circle(1.5f);
        Assert.Equal(ObstacleShape2DKind.Circle, circle.Kind);
        Assert.Equal(1.5f, circle.Radius);
        Assert.Throws<InvalidOperationException>(() => _ = circle.HalfExtents);
        Assert.NotEqual(ObstacleShape2D.Default, circle);
        Assert.Equal(circle.GetHashCode(), ObstacleShape2D.Circle(1.5f).GetHashCode());

        Assert.Equal(ObstacleShape3D.Box(new Vector3(0.5f, 0.5f, 0.5f)), default);
        Assert.Equal(new Vector3(0.5f, 0.5f, 0.5f), default(ObstacleShape3D).HalfExtents);
        Assert.Throws<InvalidOperationException>(() => _ = default(ObstacleShape3D).Radius);
        Assert.Throws<InvalidOperationException>(() => _ = default(ObstacleShape3D).Height);
        var cylinder = ObstacleShape3D.Cylinder(1.25f, 3.0f);
        Assert.Equal(ObstacleShape3DKind.Cylinder, cylinder.Kind);
        Assert.Equal(1.25f, cylinder.Radius);
        Assert.Equal(3.0f, cylinder.Height);
        Assert.Throws<InvalidOperationException>(() => _ = cylinder.HalfExtents);
        Assert.NotEqual(ObstacleShape3D.Default, cylinder);
        Assert.Equal(cylinder.GetHashCode(), ObstacleShape3D.Cylinder(1.25f, 3.0f).GetHashCode());

        Assert.Equal(AreaModifierShape.Box(Vector3.One), default);
        Assert.Equal(Vector3.One, default(AreaModifierShape).HalfExtents);
    }

    [Fact]
    public void NavAreaId_Refuses_An_Area_Above_63()
    {
        Assert.Equal((byte)63, new NavAreaId(63).Value);
        Assert.Equal(NavAreaId.Walkable, default);
        Assert.Equal(new NavAreaId(1), NavAreaId.NotWalkable);
        Assert.Equal(new NavAreaId(2), NavAreaId.Jump);
        Assert.Throws<ArgumentOutOfRangeException>(() => new NavAreaId(64));
        Assert.Throws<ArgumentOutOfRangeException>(() => new NavAreaId(255));
    }

    [Fact]
    public void Unset_Bake_Settings_Read_As_Their_Defaults()
    {
        NavMeshBakeSettings3D settings = default;
        Assert.Equal((0.3f, 0.2f), (settings.CellSize, settings.CellHeight));
        Assert.Equal((8, 20), (settings.MinRegionArea, settings.MergeRegionArea));
        Assert.Equal((12f, 1.3f), (settings.MaxEdgeLength, settings.MaxSimplificationError));
        Assert.Equal(6, settings.MaxVertsPerPoly);
        Assert.Equal((6f, 1f), (settings.DetailSampleDistance, settings.DetailSampleMaxError));
        Assert.False(settings.TwoSidedSurfaces);
        Assert.Equal(6, default(NavMeshBakeSettings2D).MaxVertsPerPoly);
    }

    [Fact]
    public void Bake_Settings_Refuse_What_A_Bake_Refuses()
    {
        NavMeshBakeSettings3D settings = default;
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.CellSize = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.CellHeight = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.MinRegionArea = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.MergeRegionArea = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.MaxEdgeLength = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.MaxSimplificationError = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.MaxVertsPerPoly = 2);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.MaxVertsPerPoly = 7);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.DetailSampleDistance = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => settings.DetailSampleMaxError = float.PositiveInfinity);
        NavMeshBakeSettings2D flat = default;
        Assert.Throws<ArgumentOutOfRangeException>(() => flat.MaxVertsPerPoly = 2);
        Assert.Throws<ArgumentOutOfRangeException>(() => flat.MaxVertsPerPoly = 256);
    }

    [Fact]
    public void NavAreaCosts_Set_InvalidInput_ThrowsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(default, default, -1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(default, default, float.NaN));
    }

    [Fact]
    public void Navigation_Surface_Exposes_Public_API()
    {
        Assert.False(typeof(FfiNavMeshBakeSettings3D).IsPublic);
    }

    [Fact]
    public void NavigationWorld_StaticQueries_RejectInvalidInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavigationWorld3D.FindPath(new Vector3(float.NaN, 0f, 0f), Vector3.Zero)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
        {
            _ = NavigationWorld3D.FindPathAsync(
                Vector3.Zero,
                new Vector3(float.PositiveInfinity, 0f, 0f),
                cancellationToken: TestContext.Current.CancellationToken
            );
        });
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld3D.SamplePosition(Vector3.Zero, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavigationWorld3D.Raycast(Vector3.Zero, new Vector3(0f, float.NaN, 0f), out _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavigationWorld2D.FindPath(new Vector2(float.NaN, 0f), Vector2.Zero)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => NavigationWorld2D.SamplePosition(Vector2.Zero, -1f, out _));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NavigationWorld2D.Raycast(Vector2.Zero, new Vector2(float.NaN, 0f), out _)
        );
    }

    [Fact]
    public void Shapes_Refuse_Dimensions_That_Are_Not_Positive()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Box(new Vector2(1f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Box(new Vector2(float.NaN, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape2D.Circle(0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape3D.Box(new Vector3(1f, 0f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape3D.Box(new Vector3(1f, float.NaN, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape3D.Cylinder(0f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => ObstacleShape3D.Cylinder(1f, -1f));
    }

    [Fact]
    public void FfiOffMeshLinkData_Layout_Is_36_Bytes()
    {
        // 2*Vec3 (12 each) + 4 padding bytes + f32 + u32 = 36, align 4.
        Assert.Equal(36, Marshal.SizeOf<FfiOffMeshLinkData>());
    }

    [Fact]
    public void OffMeshLinkData_Tag_Roundtrip_For_Jump()
    {
        var link = new OffMeshLinkData(new Vector3(0, 0, 0), new Vector3(5, 0, 0), bidirectional: false, tag: "jump");
        Assert.Equal("jump", link.Tag);
    }
}
