using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Terrain2D;
using Xunit;
using TerrainComponent = Acacia.Engine.Terrain2D.Terrain2D;

namespace Acacia.Engine.Tests;

public class Terrain2DTests
{
    [Fact]
    public void SetPointsThenGetPointsRoundTrips()
    {
        WithTerrain(
            terrain =>
            {
                ShapePoint[] points = AuthoredPoints();
                terrain.SetPoints(points);
                Assert.Equal(points.Length, terrain.PointCount);
                Assert.Equal(points, terrain.GetPoints());
                for (int index = 0; index < points.Length; index++)
                    Assert.Equal(points[index], terrain.GetPoint(index));

                Assert.Null(terrain.Profile);
                var profileId = AssetId.New();
                terrain.Profile = new ShapeProfileAsset { Id = profileId };
                Assert.Equal(profileId, terrain.Profile!.Id);
                terrain.Profile = null;
                Assert.Null(terrain.Profile);

                terrain.IsOpenEnded = true;
                terrain.SplineDetail = 32;
                terrain.CornerAngleThreshold = 45f;
                terrain.FillPixelsPerUnit = 64f;
                terrain.WorldSpaceUV = true;
                terrain.StretchUV = true;
                terrain.Color = new Color(0.25f, 0.5f, 0.75f, 0.875f);
                terrain.SortLayer = 3;
                terrain.SortOrder = -12;
                terrain.UpdateCollider = false;
                terrain.ColliderDetail = 12;
                terrain.ColliderOffset = -0.25f;

                Assert.True(terrain.IsOpenEnded);
                Assert.Equal(32, terrain.SplineDetail);
                Assert.Equal(45f, terrain.CornerAngleThreshold);
                Assert.Equal(64f, terrain.FillPixelsPerUnit);
                Assert.True(terrain.WorldSpaceUV);
                Assert.True(terrain.StretchUV);
                Assert.Equal(new Color(0.25f, 0.5f, 0.75f, 0.875f), terrain.Color);
                Assert.Equal((byte)3, terrain.SortLayer);
                Assert.Equal((short)-12, terrain.SortOrder);
                Assert.False(terrain.UpdateCollider);
                Assert.Equal(12, terrain.ColliderDetail);
                Assert.Equal(-0.25f, terrain.ColliderOffset);
                Assert.Equal(points, terrain.GetPoints());
            },
            "acacia_terrain2d_set_points",
            "acacia_terrain2d_get_points",
            "acacia_terrain2d_get_point_count",
            "acacia_terrain2d_get_point",
            "acacia_terrain2d_get_profile",
            "acacia_terrain2d_set_profile",
            "acacia_terrain2d_get_is_open_ended",
            "acacia_terrain2d_set_is_open_ended",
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
                ShapePoint[] points = AuthoredPoints();
                var inserted = new ShapePoint(new Vector2(1f, 2f), SpriteVariant: -2, Corner: false);
                var appended = new ShapePoint(new Vector2(-1f, 3f), Height: 0.5f);
                terrain.SetPoints(points);

                terrain.InsertPoint(1, inserted);

                Assert.Equal(points.Length + 1, terrain.PointCount);
                Assert.Equal(new[] { points[0], inserted, points[1], points[2] }, terrain.GetPoints());
                terrain.InsertPoint(terrain.PointCount, appended);
                Assert.Equal(points.Length + 2, terrain.PointCount);
                Assert.Equal(new[] { points[0], inserted, points[1], points[2], appended }, terrain.GetPoints());
                Assert.Throws<ArgumentOutOfRangeException>(() => terrain.InsertPoint(-1, inserted));
                Assert.Throws<ArgumentOutOfRangeException>(() => terrain.InsertPoint(terrain.PointCount + 1, inserted));
            },
            "acacia_terrain2d_set_points",
            "acacia_terrain2d_get_points",
            "acacia_terrain2d_get_point_count",
            "acacia_terrain2d_insert_point"
        );
    }

    [Fact]
    public void ShapeOutlineSplitKeepsTheCurve()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "terrain2d.outline",
                "acacia_shape_outline_split",
                "acacia_shape_outline_evaluate",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ShapePoint start = AuthoredPoints()[0];
        ShapePoint end = AuthoredPoints()[1];
        ShapePoint[] original = { start, end };
        foreach (float splitAt in new[] { 0.25f, 0.5f, 0.75f })
        {
            ShapeOutline.Split(start, end, splitAt, out var newStart, out var inserted, out var newEnd);
            ShapePoint[] halves = { newStart, inserted, newEnd };
            Assert.Equal(ShapeTangentMode.Continuous, inserted.Mode);
            Assert.Equal(start.SpriteVariant, inserted.SpriteVariant);
            Assert.Equal(start.LeftTangent, newStart.LeftTangent);
            Assert.Equal(end.RightTangent, newEnd.RightTangent);
            for (int sample = 0; sample <= 32; sample++)
            {
                float t = sample / 32f;
                AssertNear(
                    ShapeOutline.Evaluate(original, true, 0, splitAt * t),
                    ShapeOutline.Evaluate(halves, true, 0, t)
                );
                AssertNear(
                    ShapeOutline.Evaluate(original, true, 0, splitAt + (1f - splitAt) * t),
                    ShapeOutline.Evaluate(halves, true, 1, t)
                );
            }
        }
    }

    [Fact]
    public void InvalidDetailThrows()
    {
        var terrain = new TerrainComponent(new EntityRef(new Entity { Bits = 1001 }));
        foreach (int detail in new[] { int.MinValue, -1, 0, 65, int.MaxValue })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => terrain.SplineDetail = detail);
            Assert.Throws<ArgumentOutOfRangeException>(() => terrain.ColliderDetail = detail);
        }
    }

    private static ShapePoint[] AuthoredPoints() =>
        new[]
        {
            new ShapePoint(
                new Vector2(0f, 0f),
                new Vector2(-1f, 0.25f),
                new Vector2(1f, 3f),
                ShapeTangentMode.Broken,
                Height: 1.5f,
                SpriteVariant: -3,
                Corner: false
            ),
            new ShapePoint(
                new Vector2(5f, 1f),
                new Vector2(-2f, 2f),
                new Vector2(2f, -2f),
                ShapeTangentMode.Continuous,
                Height: 0.75f,
                SpriteVariant: 2
            ),
            new ShapePoint(new Vector2(0f, 4f)),
        };

    private static void AssertNear(Vector2 expected, Vector2 actual) =>
        Assert.True(Vector2.Distance(expected, actual) < 0.0001f, $"Expected {expected}, got {actual}.");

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
            var terrain = TerrainComponent.Of(new EntityRef(entity));
            test(terrain);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }
}
