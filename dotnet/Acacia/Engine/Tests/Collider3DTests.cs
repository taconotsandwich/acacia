using System.Numerics;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics3D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Collider3D.Shape"/> checks a <see cref="ColliderShape3D"/> in managed code before any native
/// call, so the rejection cases run without a native world. With a built runtime, every variant passes the
/// native shape checks and reads back from a collider unchanged.
/// </summary>
public class Collider3DTests
{
    private static Entity TestEntity(ulong bits) => new Entity(bits);

    private static Vector3[] Triangle() =>
        new[] { new Vector3(0f, 0f, 0f), new Vector3(1f, 0f, 0f), new Vector3(0f, 1f, 0f) };

    /// <summary>A grid of heights with <paramref name="cols"/> columns, filled row by row.</summary>
    private static float[,] Grid(int cols, params float[] heights)
    {
        var grid = new float[heights.Length / cols, cols];
        for (int i = 0; i < heights.Length; i++)
            grid[i / cols, i % cols] = heights[i];
        return grid;
    }

    /// <summary>A valid shape of every variant.</summary>
    public static TheoryData<ColliderShape3D> EveryShape() =>
        new()
        {
            new ColliderShape3D.Sphere(0.75f),
            new ColliderShape3D.Box(new Vector3(0.5f, 1f, 1.5f)),
            new ColliderShape3D.Capsule(0.5f, 0.25f),
            new ColliderShape3D.Cylinder(1f, 0.5f),
            new ColliderShape3D.Cone(1f, 0.5f),
            new ColliderShape3D.ConvexHull(new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY, Vector3.UnitZ }),
            new ColliderShape3D.Mesh(Triangle(), new uint[] { 0, 1, 2 }),
            new ColliderShape3D.Heightfield(Grid(3, 0f, 0.5f, 1f, 0.25f, 0.75f, 1.25f), new Vector3(4f, 1f, 2f)),
        };

    /// <summary>A shape of each variant that breaks one native rule, and the field the rejection names.</summary>
    public static TheoryData<ColliderShape3D, string> RejectedShapes() =>
        new()
        {
            { new ColliderShape3D.Sphere(0f), "value.Radius" },
            { new ColliderShape3D.Box(new Vector3(1f, -1f, 1f)), "value.HalfExtents" },
            { new ColliderShape3D.Capsule(-0.1f, 0.5f), "value.HalfHeight" },
            { new ColliderShape3D.Capsule(0.5f, float.PositiveInfinity), "value.Radius" },
            { new ColliderShape3D.Cylinder(0f, 0.5f), "value.HalfHeight" },
            { new ColliderShape3D.Cone(1f, -0.5f), "value.Radius" },
            { new ColliderShape3D.ConvexHull(Array.Empty<Vector3>()), "value.Points" },
            { new ColliderShape3D.ConvexHull(new[] { new Vector3(float.NaN, 0f, 0f) }), "value.Points[0]" },
            { new ColliderShape3D.Mesh(Array.Empty<Vector3>(), new uint[] { 0, 1, 2 }), "value.Vertices" },
            { new ColliderShape3D.Mesh(Triangle(), Array.Empty<uint>()), "value.Indices" },
            { new ColliderShape3D.Mesh(Triangle(), new uint[] { 0, 1 }), "value.Indices" },
            { new ColliderShape3D.Mesh(Triangle(), new uint[] { 0, 1, 9 }), "value.Indices" },
            {
                new ColliderShape3D.Mesh(
                    new[] { new Vector3(float.NaN, 0f, 0f), new Vector3(1f, 0f, 0f), new Vector3(0f, 1f, 0f) },
                    new uint[] { 0, 1, 2 }
                ),
                "value.Vertices[0]"
            },
            { new ColliderShape3D.Heightfield(new float[0, 2], Vector3.One), "value.Heights" },
            { new ColliderShape3D.Heightfield(Grid(2, 0f, float.NaN), Vector3.One), "value.Heights[0,1]" },
            { new ColliderShape3D.Heightfield(new float[1, 1], new Vector3(1f, 0f, 1f)), "value.Scale" },
        };

    [Fact]
    public void Shape_RejectsNull()
    {
        var collider = new Collider3D(TestEntity(201));

        ArgumentNullException error = Assert.Throws<ArgumentNullException>(() => collider.Shape = null!);

        Assert.Equal("value", error.ParamName);
    }

    [Theory]
    [MemberData(nameof(RejectedShapes))]
    public void Shape_RejectsAShapeTheNativeLayerRefuses(ColliderShape3D shape, string field)
    {
        var collider = new Collider3D(TestEntity(202));

        ArgumentException error = Assert.ThrowsAny<ArgumentException>(() => collider.Shape = shape);

        Assert.Equal(field, error.ParamName);
    }

    [Fact]
    public void Shapes_WithTheSameContentAreEqual()
    {
        Assert.Equal(new ColliderShape3D.Sphere(0.5f), new ColliderShape3D.Sphere(0.5f));
        Assert.NotEqual(new ColliderShape3D.Sphere(0.5f), new ColliderShape3D.Sphere(1f));
        Assert.NotEqual<ColliderShape3D>(new ColliderShape3D.Cylinder(1f, 0.5f), new ColliderShape3D.Cone(1f, 0.5f));
        Assert.Equal(
            new ColliderShape3D.Mesh(Triangle(), new uint[] { 0, 1, 2 }),
            new ColliderShape3D.Mesh(Triangle(), new uint[] { 0, 1, 2 })
        );
        Assert.NotEqual(
            new ColliderShape3D.Mesh(Triangle(), new uint[] { 0, 1, 2 }),
            new ColliderShape3D.Mesh(Triangle(), new uint[] { 0, 2, 1 })
        );
        Assert.Equal(
            new ColliderShape3D.ConvexHull(new[] { Vector3.UnitX }),
            new ColliderShape3D.ConvexHull(new[] { Vector3.UnitX })
        );
        Assert.Equal(
            new ColliderShape3D.Heightfield(Grid(2, 1f, 2f), Vector3.One),
            new ColliderShape3D.Heightfield(Grid(2, 1f, 2f), Vector3.One)
        );
        Assert.NotEqual(
            new ColliderShape3D.Heightfield(Grid(2, 1f, 2f), Vector3.One),
            new ColliderShape3D.Heightfield(Grid(1, 1f, 2f), Vector3.One)
        );
    }

    [Fact]
    public void Shape_WithAValidMesh_ReachesTheNativeLayer()
    {
        // With no world installed the native side reports an error, which surfaces as the
        // physics-failure InvalidOperationException: the shape crossed the boundary.
        if (
            !NativeFfiFixture.IsAvailable(
                "physics3d.collider-shape",
                "acacia_collider3d_set_shape",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return; // Fresh checkout without a built runtime: nothing to probe.

        var collider = new Collider3D(TestEntity(203));

        Assert.Throws<InvalidOperationException>(() =>
            collider.Shape = new ColliderShape3D.Mesh(Triangle(), new uint[] { 0, 1, 2 })
        );
    }

    [Theory]
    [MemberData(nameof(EveryShape))]
    public void EveryShape_PassesTheNativeShapeChecks(ColliderShape3D shape)
    {
        if (!HasNativeWorld("physics3d.shape-query", "acacia_physics3d_depenetration"))
            return;

        // An empty world holds nothing to push the shape out of.
        WithWorld(() => Assert.Equal(Vector3.Zero, Physics3D.Physics3D.Depenetration(shape, Vector3.Zero)));
    }

    [Theory]
    [MemberData(nameof(EveryShape))]
    public void EveryShape_RoundTripsThroughACollider(ColliderShape3D shape)
    {
        if (!HasColliderWorld())
            return;

        WithWorld(() =>
        {
            Collider3D collider = AttachCollider();

            collider.Shape = shape;

            Assert.Equal(shape, collider.Shape);
        });
    }

    [Fact]
    public void Collider_StartsAsAUnitCubeAndRoundTripsItsProperties()
    {
        if (!HasColliderWorld())
            return;

        WithWorld(() =>
        {
            Collider3D collider = AttachCollider();

            Assert.Equal(new ColliderShape3D.Box(new Vector3(0.5f)), collider.Shape);

            collider.IsTrigger = true;
            collider.Friction = 0.25f;
            collider.Restitution = 0.75f;
            collider.FrictionCombine = CombineMode.Maximum;
            collider.RestitutionCombine = CombineMode.Multiply;
            collider.Filter = new CollisionFilter(0x2u, 0x6u);
            collider.Offset = new Vector3(1f, -2f, 3f);
            collider.Density = 2.5f;
            collider.ContactSkin = 0.05f;

            Assert.True(collider.IsTrigger);
            Assert.Equal(0.25f, collider.Friction);
            Assert.Equal(0.75f, collider.Restitution);
            Assert.Equal(CombineMode.Maximum, collider.FrictionCombine);
            Assert.Equal(CombineMode.Multiply, collider.RestitutionCombine);
            Assert.Equal(new CollisionFilter(0x2u, 0x6u), collider.Filter);
            Assert.Equal(new Vector3(1f, -2f, 3f), collider.Offset);
            Assert.Equal(2.5f, collider.Density);
            Assert.Equal(0.05f, collider.ContactSkin);
            Assert.Equal(new ColliderShape3D.Box(new Vector3(0.5f)), collider.Shape);
        });
    }

    private static Collider3D AttachCollider()
    {
        Entity entity = NativeMethods.acacia_entity_create();
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_physics3d_test_world_attach_collider(entity));
        return new Collider3D(entity);
    }

    private static bool HasColliderWorld() =>
        HasNativeWorld(
            "physics3d.collider",
            "acacia_entity_create",
            "acacia_physics3d_test_world_attach_collider",
            "acacia_collider3d_get_shape",
            "acacia_collider3d_get_shape_data",
            "acacia_collider3d_set_shape",
            "acacia_collider3d_get_props",
            "acacia_collider3d_set_props"
        );

    private static bool HasNativeWorld(string capability, params string[] exports) =>
        NativeFfiFixture.IsAvailable(
            capability,
            [
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_error_get_last",
                "acacia_error_clear",
                .. exports,
            ]
        );

    private static void WithWorld(Action action)
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
