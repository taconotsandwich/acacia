using System.Numerics;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics2D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Collider2D.Shape"/> checks a <see cref="ColliderShape2D"/> in managed code before any native
/// call, so the rejection cases run without a native world. With a built runtime, every variant passes the
/// native shape checks of a 2D physics world and reads back from a collider unchanged.
/// </summary>
public class Collider2DTests
{
    private static Entity TestEntity(ulong bits) => new Entity(bits);

    /// <summary>A valid shape of every variant.</summary>
    public static TheoryData<ColliderShape2D> EveryShape() =>
        new()
        {
            new ColliderShape2D.Circle(0.75f),
            new ColliderShape2D.Box(new Vector2(0.5f, 1.5f)),
            new ColliderShape2D.Capsule(0.5f, 0.25f),
            new ColliderShape2D.Polygon(new[] { new Vector2(-1f, 0f), new Vector2(1f, 0f), new Vector2(0f, 1f) }),
            new ColliderShape2D.Edge(new[] { new Vector2(-4f, 3f), new Vector2(0f, 0f), new Vector2(4f, 0f) }),
        };

    /// <summary>A shape of each variant that breaks one native rule, and the field the rejection names.</summary>
    public static TheoryData<ColliderShape2D, string> RejectedShapes() =>
        new()
        {
            { new ColliderShape2D.Circle(-1f), "value.Radius" },
            { new ColliderShape2D.Box(new Vector2(2f, 0f)), "value.HalfExtents" },
            { new ColliderShape2D.Capsule(-0.1f, 0.5f), "value.HalfHeight" },
            { new ColliderShape2D.Capsule(0.5f, 0f), "value.Radius" },
            { new ColliderShape2D.Polygon(new[] { Vector2.Zero, Vector2.UnitX }), "value.Vertices" },
            {
                new ColliderShape2D.Polygon(new[] { Vector2.Zero, Vector2.UnitX, new Vector2(float.NaN, 1f) }),
                "value.Vertices[2]"
            },
            { new ColliderShape2D.Edge(new[] { Vector2.One }), "value.Points" },
            { new ColliderShape2D.Edge(Array.Empty<Vector2>()), "value.Points" },
            {
                new ColliderShape2D.Edge(new[] { Vector2.Zero, new Vector2(0f, float.PositiveInfinity) }),
                "value.Points[1]"
            },
        };

    [Fact]
    public void Shape_RejectsNull()
    {
        var collider = new Collider2D(TestEntity(401));

        ArgumentNullException error = Assert.Throws<ArgumentNullException>(() => collider.Shape = null!);

        Assert.Equal("value", error.ParamName);
    }

    [Theory]
    [MemberData(nameof(RejectedShapes))]
    public void Shape_RejectsAShapeTheNativeLayerRefuses(ColliderShape2D shape, string field)
    {
        var collider = new Collider2D(TestEntity(402));

        ArgumentException error = Assert.ThrowsAny<ArgumentException>(() => collider.Shape = shape);

        Assert.Equal(field, error.ParamName);
    }

    [Fact]
    public void Shapes_WithTheSameContentAreEqual()
    {
        Assert.Equal(new ColliderShape2D.Circle(0.5f), new ColliderShape2D.Circle(0.5f));
        Assert.NotEqual(new ColliderShape2D.Circle(0.5f), new ColliderShape2D.Circle(1f));
        Assert.NotEqual<ColliderShape2D>(new ColliderShape2D.Circle(0.5f), new ColliderShape2D.Box(Vector2.One));
        Assert.Equal(
            new ColliderShape2D.Edge(new[] { Vector2.Zero, Vector2.One }),
            new ColliderShape2D.Edge(new[] { Vector2.Zero, Vector2.One })
        );
        Assert.NotEqual(
            new ColliderShape2D.Edge(new[] { Vector2.Zero, Vector2.One }),
            new ColliderShape2D.Edge(new[] { Vector2.One, Vector2.Zero })
        );
        Assert.NotEqual<ColliderShape2D>(
            new ColliderShape2D.Edge(new[] { Vector2.Zero, Vector2.One, Vector2.UnitX }),
            new ColliderShape2D.Polygon(new[] { Vector2.Zero, Vector2.One, Vector2.UnitX })
        );
    }

    [Theory]
    [MemberData(nameof(EveryShape))]
    public void EveryShape_RoundTripsThroughACollider(ColliderShape2D shape)
    {
        if (!HasColliderWorld())
            return;

        WithWorld(() =>
        {
            Collider2D collider = AttachCollider();

            collider.Shape = shape;

            Assert.Equal(shape, collider.Shape);
        });
    }

    [Fact]
    public void EdgeShape_ReadsBackAfterItsPointCountChanges()
    {
        if (!HasColliderWorld())
            return;

        WithWorld(() =>
        {
            Collider2D collider = AttachCollider();
            Vector2[] points = { new(-4f, 3f), new(0f, 0f), new(4f, 0f) };

            collider.Shape = new ColliderShape2D.Edge(points);

            Assert.Equal(points, Assert.IsType<ColliderShape2D.Edge>(collider.Shape).Points);

            collider.Shape = new ColliderShape2D.Edge(points[1..]);

            Assert.Equal(points[1..], Assert.IsType<ColliderShape2D.Edge>(collider.Shape).Points);
        });
    }

    [Fact]
    public void Collider_StartsAsAUnitSquareAndRoundTripsItsProperties()
    {
        if (!HasColliderWorld())
            return;

        WithWorld(() =>
        {
            Collider2D collider = AttachCollider();

            Assert.Equal(new ColliderShape2D.Box(new Vector2(0.5f)), collider.Shape);

            collider.IsTrigger = true;
            collider.Friction = 0.25f;
            collider.Restitution = 0.75f;
            collider.FrictionCombine = CombineMode.Minimum;
            collider.RestitutionCombine = CombineMode.Maximum;
            collider.Filter = new CollisionFilter(0x4u, 0x5u);
            collider.Offset = new Vector2(-1f, 2f);
            collider.Density = 3f;
            collider.ContactSkin = 0.02f;

            Assert.True(collider.IsTrigger);
            Assert.Equal(0.25f, collider.Friction);
            Assert.Equal(0.75f, collider.Restitution);
            Assert.Equal(CombineMode.Minimum, collider.FrictionCombine);
            Assert.Equal(CombineMode.Maximum, collider.RestitutionCombine);
            Assert.Equal(new CollisionFilter(0x4u, 0x5u), collider.Filter);
            Assert.Equal(new Vector2(-1f, 2f), collider.Offset);
            Assert.Equal(3f, collider.Density);
            Assert.Equal(0.02f, collider.ContactSkin);
            Assert.Equal(new ColliderShape2D.Box(new Vector2(0.5f)), collider.Shape);
        });
    }

    private static Collider2D AttachCollider()
    {
        Entity entity = NativeMethods.acacia_entity_create();
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_physics2d_test_world_attach_collider(entity));
        return new Collider2D(entity);
    }

    private static bool HasColliderWorld() =>
        HasNativeWorld(
            "physics2d.collider",
            "acacia_entity_create",
            "acacia_physics2d_test_world_attach_collider",
            "acacia_collider2d_get_shape",
            "acacia_collider2d_get_shape_points",
            "acacia_collider2d_set_shape",
            "acacia_collider2d_get_props",
            "acacia_collider2d_set_props"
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
