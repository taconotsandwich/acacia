using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Terrain2D;
using Xunit;
using TerrainComponent = Acacia.Engine.Terrain2D.Terrain2D;

namespace Acacia.Engine.Tests;

public class Terrain2DTests
{
    [Fact]
    public void SetSplineThenReadItBackRoundTrips()
    {
        WithTerrain(
            terrain =>
            {
                var spline = AuthoredSpline();
                var styles = AuthoredStyles();
                terrain.SetSpline(spline, styles);
                Assert.Equal(spline.Points.Count, terrain.PointCount);
                Assert.Equal(spline.Points, terrain.Spline.Points);
                Assert.True(terrain.Spline.Closed);
                Assert.Equal(styles.Values, terrain.PointStyles.Values);
                for (int index = 0; index < spline.Points.Count; index++)
                    Assert.Equal(spline.Points[index], terrain.GetPoint(index));
                terrain.SetSpline(new Spline2D { Points = spline.Points }, styles);
                Assert.False(terrain.Spline.Closed);
                Assert.Throws<ArgumentException>(() =>
                    terrain.SetSpline(spline, new SplineData<ShapePointStyle>(styles.Values.Skip(1)))
                );
                Assert.Throws<ArgumentOutOfRangeException>(() =>
                    terrain.SetPoint(0, spline.Points[0], new ShapePointStyle { Height = -1f })
                );
                terrain.SetSpline(spline, styles);

                Assert.Null(terrain.Profile);
                var profileId = AssetId.New();
                terrain.Profile = AssetRef<ShapeProfileAsset>.From(profileId);
                Assert.Equal(profileId, terrain.Profile!.Value.Id);
                terrain.Profile = null;
                Assert.Null(terrain.Profile);

                terrain.SplineDetail = 32;
                terrain.CornerAngleThreshold = 0.75f;
                terrain.FillPixelsPerUnit = 64f;
                terrain.WorldSpaceUV = true;
                terrain.StretchUV = true;
                terrain.Color = new Color(0.25f, 0.5f, 0.75f, 0.875f);
                terrain.SortLayer = 3;
                terrain.SortOrder = -12;
                terrain.UpdateCollider = false;
                terrain.ColliderDetail = 12;
                terrain.ColliderOffset = -0.25f;

                Assert.Equal(32, terrain.SplineDetail);
                Assert.Equal(0.75f, terrain.CornerAngleThreshold);
                Assert.Equal(64f, terrain.FillPixelsPerUnit);
                Assert.True(terrain.WorldSpaceUV);
                Assert.True(terrain.StretchUV);
                Assert.Equal(new Color(0.25f, 0.5f, 0.75f, 0.875f), terrain.Color);
                Assert.Equal(new SortLayer(3), terrain.SortLayer);
                Assert.Equal(new SortOrder(-12), terrain.SortOrder);
                Assert.False(terrain.UpdateCollider);
                Assert.Equal(12, terrain.ColliderDetail);
                Assert.Equal(-0.25f, terrain.ColliderOffset);
                Assert.Equal(spline.Points, terrain.Spline.Points);
            },
            "acacia_spline2d_validate",
            "acacia_terrain2d_set_spline",
            "acacia_terrain2d_get_spline",
            "acacia_terrain2d_set_point",
            "acacia_terrain2d_get_point_count",
            "acacia_terrain2d_get_point",
            "acacia_terrain2d_get_profile",
            "acacia_terrain2d_set_profile",
            "acacia_terrain2d_get_spline_detail",
            "acacia_terrain2d_set_spline_detail",
            "acacia_terrain2d_get_corner_angle_threshold",
            "acacia_terrain2d_set_corner_angle_threshold",
            "acacia_terrain2d_get_fill_pixels_per_unit",
            "acacia_terrain2d_set_fill_pixels_per_unit",
            "acacia_terrain2d_get_world_space_uv",
            "acacia_terrain2d_set_world_space_uv",
            "acacia_terrain2d_get_stretch_uv",
            "acacia_terrain2d_set_stretch_uv",
            "acacia_terrain2d_get_color",
            "acacia_terrain2d_set_color",
            "acacia_terrain2d_get_sort_layer",
            "acacia_terrain2d_set_sort_layer",
            "acacia_terrain2d_get_sort_order",
            "acacia_terrain2d_set_sort_order",
            "acacia_terrain2d_get_update_collider",
            "acacia_terrain2d_set_update_collider",
            "acacia_terrain2d_get_collider_detail",
            "acacia_terrain2d_set_collider_detail",
            "acacia_terrain2d_get_collider_offset",
            "acacia_terrain2d_set_collider_offset"
        );
    }

    [Fact]
    public void InsertPointKeepsOrder()
    {
        WithTerrain(
            terrain =>
            {
                var points = AuthoredSpline().Points;
                var styles = AuthoredStyles().Values;
                var inserted = new SplinePoint2D(new Vector2(1f, 2f));
                var insertedStyle = new ShapePointStyle(1f, -2, false);
                var appended = new SplinePoint2D(new Vector2(-1f, 3f), Mode: SplineTangentMode.Auto);
                var appendedStyle = new ShapePointStyle { Height = 0.5f };
                terrain.SetSpline(AuthoredSpline(), AuthoredStyles());

                terrain.InsertPoint(1, inserted, insertedStyle);

                Assert.Equal(points.Count + 1, terrain.PointCount);
                Assert.Equal(new[] { points[0], inserted, points[1], points[2] }, terrain.Spline.Points);
                Assert.Equal(new[] { styles[0], insertedStyle, styles[1], styles[2] }, terrain.PointStyles.Values);
                terrain.InsertPoint(terrain.PointCount, appended, appendedStyle);
                Assert.Equal(points.Count + 2, terrain.PointCount);
                Assert.Equal(appended, terrain.GetPoint(4));
                Assert.Equal(appendedStyle, terrain.PointStyles.Values[4]);
                terrain.RemovePoint(1);
                Assert.Equal(new[] { points[0], points[1], points[2], appended }, terrain.Spline.Points);
                Assert.Throws<ArgumentOutOfRangeException>(() => terrain.InsertPoint(-1, inserted, insertedStyle));
                Assert.Throws<ArgumentOutOfRangeException>(() =>
                    terrain.InsertPoint(terrain.PointCount + 1, inserted, insertedStyle)
                );
            },
            "acacia_spline2d_validate",
            "acacia_terrain2d_set_spline",
            "acacia_terrain2d_get_spline",
            "acacia_terrain2d_get_point_count",
            "acacia_terrain2d_get_point",
            "acacia_terrain2d_insert_point",
            "acacia_terrain2d_remove_point"
        );
    }

    [Fact]
    public void ASplitPointTakesTheBlendedStyleOfItsSegment()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "terrain2d.outline",
                "acacia_spline2d_validate",
                "acacia_terrain2d_split_style",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        var spline = AuthoredSpline();
        var open = new Spline2D { Points = spline.Points };
        var styles = AuthoredStyles();
        Assert.True(TerrainComponent.TrySplitStyle(open, styles, 0.25f, out int index, out var style));
        Assert.Equal(1, index);
        Assert.Equal(new ShapePointStyle(1.125f, -3, true), style);
        Assert.True(TerrainComponent.TrySplitStyle(open, styles, 0.75f, out index, out style));
        Assert.Equal(2, index);
        Assert.Equal(new ShapePointStyle(0.875f, 2, true), style);
        var single = new Spline2D { Points = [spline.Points[0]] };
        Assert.False(
            TerrainComponent.TrySplitStyle(
                single,
                new SplineData<ShapePointStyle>([styles.Values[0]]),
                0.5f,
                out _,
                out _
            )
        );
        Assert.Throws<ArgumentException>(() =>
            TerrainComponent.TrySplitStyle(spline, new SplineData<ShapePointStyle>([]), 0.5f, out _, out _)
        );
    }

    [Fact]
    public void AnOutlineFollowsItsSplineCounterclockwise()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "terrain2d.outline",
                "acacia_spline2d_validate",
                "acacia_terrain2d_compute_outline",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        Vector2[] clockwise = [new(0f, 0f), new(0f, 2f), new(2f, 2f), new(2f, 0f)];
        var square = new Spline2D
        {
            Points = clockwise.Select(position => new SplinePoint2D(position)).ToArray(),
            Closed = true,
        };
        var outline = new List<Vector2> { Vector2.One };
        Assert.Equal(4, TerrainComponent.ComputeOutline(square, 16, outline));
        Assert.Equal(new[] { clockwise[0], clockwise[3], clockwise[2], clockwise[1] }, outline);
        TerrainComponent.ComputeOutline(new Spline2D { Points = square.Points }, 16, outline);
        Assert.Equal(clockwise, outline);
        var pair = new Spline2D { Points = square.Points.Take(2).ToArray(), Closed = true };
        Assert.Equal(0, TerrainComponent.ComputeOutline(pair, 16, outline));
        Assert.Empty(outline);
    }

    [Fact]
    public void AnUnsetPointStyleHoldsTheDefaults()
    {
        ShapePointStyle unset = default;
        Assert.Equal(new ShapePointStyle(1f, 0, true), unset);
        Assert.Equal(new ShapePointStyle(1f, 0, true).GetHashCode(), unset.GetHashCode());
        Assert.NotEqual(unset, unset with { Corner = false });
    }

    [Fact]
    public void InvalidDetailThrows()
    {
        var terrain = new TerrainComponent(new Entity(1001));
        foreach (int detail in new[] { int.MinValue, -1, 0, 65, int.MaxValue })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => terrain.SplineDetail = detail);
            Assert.Throws<ArgumentOutOfRangeException>(() => terrain.ColliderDetail = detail);
        }
    }

    private static Spline2D AuthoredSpline() =>
        new()
        {
            Points =
            [
                new SplinePoint2D(
                    new Vector2(0f, 0f),
                    new Vector2(-1f, 0.25f),
                    new Vector2(1f, 3f),
                    SplineTangentMode.Broken
                ),
                new SplinePoint2D(
                    new Vector2(5f, 1f),
                    new Vector2(-2f, 2f),
                    new Vector2(2f, -2f),
                    SplineTangentMode.Continuous
                ),
                new SplinePoint2D(new Vector2(0f, 4f)),
            ],
            Closed = true,
        };

    private static SplineData<ShapePointStyle> AuthoredStyles() =>
        new([new ShapePointStyle(1.5f, -3, false), new ShapePointStyle(0.75f, 2, true), new ShapePointStyle()]);

    private static void WithTerrain(Action<TerrainComponent> test, params string[] exports)
    {
        string[] fixtureExports =
        {
            "acacia_test_world_install",
            "acacia_test_world_uninstall",
            "acacia_terrain2d_test_world_attach",
            "acacia_entity_create",
            "acacia_component_exists",
            "acacia_error_get_last",
            "acacia_error_clear",
        };
        if (!NativeFfiFixture.IsAvailable("terrain2d.component", fixtureExports.Concat(exports).ToArray()))
            return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            Entity entity = NativeMethods.acacia_entity_create();
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_terrain2d_test_world_attach(entity));
            var terrain = TerrainComponent.Of(entity);
            test(terrain);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }
}
