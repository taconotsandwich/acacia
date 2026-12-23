using System.Numerics;
using System.Reflection;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class PhysicsApiTests
{
    [Fact]
    public void PhysicsQueryFilter3D_Defaults_To_All_Layers_And_Global_Trigger_Mode()
    {
        var query = default(PhysicsQueryFilter3D);

        Assert.Null(query.Layers);
        Assert.Equal(uint.MaxValue, query.LayerMaskValue);
        Assert.Equal(QueryTriggerMode3D.UseGlobal, query.TriggerMode);
        Assert.False(query.HitBackfaces);
        Assert.Null(query.Ignore);
    }

    [Fact]
    public void PhysicsQueryFilter3D_Uses_Explicit_Layer_Mask_Value()
    {
        var query = new PhysicsQueryFilter3D(
            (PhysicsLayerMask)0x0000_0004u,
            QueryTriggerMode3D.Only,
            HitBackfaces: true
        );

        Assert.Equal(0x0000_0004u, query.LayerMaskValue);
        Assert.Equal(QueryTriggerMode3D.Only, query.TriggerMode);
        Assert.True(query.HitBackfaces);
    }

    [Fact]
    public void PhysicsQueryFilter2D_Defaults_To_All_Layers_And_Global_Trigger_Mode()
    {
        var query = default(PhysicsQueryFilter2D);

        Assert.Null(query.Layers);
        Assert.Equal(uint.MaxValue, query.LayerMaskValue);
        Assert.Equal(QueryTriggerMode2D.UseGlobal, query.TriggerMode);
        Assert.Null(query.Ignore);
    }

    [Fact]
    public void PhysicsQueryFilter2D_Uses_Explicit_Layer_Mask_Value()
    {
        var query = new PhysicsQueryFilter2D((PhysicsLayerMask)0x0000_0008u, QueryTriggerMode2D.Only);

        Assert.Equal(0x0000_0008u, query.LayerMaskValue);
        Assert.Equal(QueryTriggerMode2D.Only, query.TriggerMode);
        Assert.Equal(
            QueryTriggerMode2D.Only,
            PhysicsGuards.RequireQueryTriggerMode2D(QueryTriggerMode2D.Only, nameof(query.TriggerMode))
        );
    }

    [Fact]
    public void Physics3D_Raycast_Overloads_Expose_PhysicsQueryFilter3D()
    {
        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.Raycast),
            typeof(bool),
            typeof(Vector3),
            typeof(Vector3),
            typeof(PhysicsHit3D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.Raycast),
            typeof(bool),
            typeof(Ray),
            typeof(PhysicsHit3D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.Raycast),
            typeof(int),
            typeof(Vector3),
            typeof(Vector3),
            typeof(Span<PhysicsHit3D>),
            typeof(float),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.Raycast),
            typeof(int),
            typeof(Ray),
            typeof(Span<PhysicsHit3D>),
            typeof(float),
            typeof(PhysicsQueryFilter3D)
        );
    }

    [Fact]
    public void Physics2D_Raycast_Overloads_Expose_PhysicsQueryFilter2D()
    {
        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.Raycast),
            typeof(bool),
            typeof(Vector2),
            typeof(Vector2),
            typeof(PhysicsHit2D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.Raycast),
            typeof(bool),
            typeof(uint),
            typeof(Vector2),
            typeof(Vector2),
            typeof(PhysicsHit2D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.Raycast),
            typeof(int),
            typeof(Vector2),
            typeof(Vector2),
            typeof(Span<PhysicsHit2D>),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.Raycast),
            typeof(int),
            typeof(uint),
            typeof(Vector2),
            typeof(Vector2),
            typeof(Span<PhysicsHit2D>),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );
    }

    [Fact]
    public void Physics3D_Overlap_And_Check_Overloads_Expose_PhysicsQueryFilter3D()
    {
        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.OverlapSphere),
            typeof(PhysicsOverlap3D[]),
            typeof(Vector3),
            typeof(float),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.OverlapBox),
            typeof(PhysicsOverlap3D[]),
            typeof(Vector3),
            typeof(Vector3),
            typeof(Quaternion),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.CheckCapsule),
            typeof(bool),
            typeof(Vector3),
            typeof(float),
            typeof(float),
            typeof(Quaternion),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.OverlapCapsule),
            typeof(PhysicsOverlap3D[]),
            typeof(Vector3),
            typeof(float),
            typeof(float),
            typeof(Quaternion),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.OverlapCapsule),
            typeof(int),
            typeof(Vector3),
            typeof(float),
            typeof(float),
            typeof(Span<PhysicsOverlap3D>),
            typeof(Quaternion),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.CapsuleCast),
            typeof(bool),
            typeof(Vector3),
            typeof(float),
            typeof(float),
            typeof(Quaternion),
            typeof(Vector3),
            typeof(PhysicsHit3D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.PointInside),
            typeof(PhysicsOverlap3D[]),
            typeof(Vector3),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.PointInside),
            typeof(int),
            typeof(Vector3),
            typeof(Span<PhysicsOverlap3D>),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.CheckPoint),
            typeof(bool),
            typeof(Vector3),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.Depenetration),
            typeof(Vector3),
            typeof(QueryShape3D),
            typeof(Vector3),
            typeof(Quaternion),
            typeof(float),
            typeof(PhysicsQueryFilter3D)
        );

        AssertPublicStaticMethod(
            typeof(Physics3D.Physics3D),
            nameof(Physics3D.Physics3D.ShapeCast),
            typeof(bool),
            typeof(QueryShape3D),
            typeof(Vector3),
            typeof(Quaternion),
            typeof(Vector3),
            typeof(PhysicsHit3D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter3D)
        );
    }

    [Fact]
    public void QueryShape3D_Validates_Dimensions_And_Equality()
    {
        Assert.Equal(QueryShape3D.Sphere(0.5f), QueryShape3D.Sphere(0.5f));
        Assert.NotEqual(QueryShape3D.Sphere(0.5f), QueryShape3D.Sphere(1.0f));
        Assert.Equal(QueryShape3D.Box(Vector3.One), QueryShape3D.Box(Vector3.One));
        Assert.Equal(QueryShape3D.Capsule(0.5f, 0.25f), QueryShape3D.Capsule(0.5f, 0.25f));
        Assert.NotEqual(QueryShape3D.Sphere(0.5f), QueryShape3D.Box(Vector3.One));

        Assert.Throws<ArgumentOutOfRangeException>(() => QueryShape3D.Sphere(0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => QueryShape3D.Box(new Vector3(1f, 0f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => QueryShape3D.Capsule(-0.1f, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => QueryShape3D.Capsule(0.5f, 0f));
    }

    [Fact]
    public void QueryShape2D_Validates_Dimensions_And_Equality()
    {
        Assert.Equal(QueryShape2D.Circle(0.5f), QueryShape2D.Circle(0.5f));
        Assert.NotEqual(QueryShape2D.Circle(0.5f), QueryShape2D.Circle(1.0f));
        Assert.Equal(QueryShape2D.Box(Vector2.One), QueryShape2D.Box(Vector2.One));
        Assert.Equal(QueryShape2D.Capsule(0.5f, 0.25f), QueryShape2D.Capsule(0.5f, 0.25f));
        Assert.NotEqual(QueryShape2D.Circle(0.5f), QueryShape2D.Box(Vector2.One));

        Assert.Throws<ArgumentOutOfRangeException>(() => QueryShape2D.Circle(0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => QueryShape2D.Box(new Vector2(1f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => QueryShape2D.Capsule(-0.1f, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => QueryShape2D.Capsule(0.5f, 0f));
    }

    [Fact]
    public void Physics2D_CircleCast_Overloads_Omit_Angle()
    {
        var overloads = typeof(Physics2D.Physics2D)
            .GetMethods(BindingFlags.Public | BindingFlags.Static)
            .Where(method => method.Name == nameof(Physics2D.Physics2D.CircleCast))
            .ToArray();
        Assert.Equal(2, overloads.Length);

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.CircleCast),
            typeof(bool),
            typeof(Vector2),
            typeof(float),
            typeof(Vector2),
            typeof(PhysicsHit2D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.CircleCast),
            typeof(bool),
            typeof(uint),
            typeof(Vector2),
            typeof(float),
            typeof(Vector2),
            typeof(PhysicsHit2D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );
    }

    [Fact]
    public void Physics2D_Overlap_And_Check_Overloads_Expose_PhysicsQueryFilter2D()
    {
        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.OverlapCircle),
            typeof(PhysicsOverlap2D[]),
            typeof(Vector2),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.OverlapCircle),
            typeof(int),
            typeof(Vector2),
            typeof(float),
            typeof(Span<PhysicsOverlap2D>),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.OverlapBox),
            typeof(int),
            typeof(Vector2),
            typeof(Vector2),
            typeof(Span<PhysicsOverlap2D>),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.PointInside),
            typeof(int),
            typeof(Vector2),
            typeof(Span<PhysicsOverlap2D>),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.CheckCircle),
            typeof(bool),
            typeof(Vector2),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.CheckBox),
            typeof(bool),
            typeof(Vector2),
            typeof(Vector2),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.CheckPoint),
            typeof(bool),
            typeof(Vector2),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.ShapeCast),
            typeof(bool),
            typeof(QueryShape2D),
            typeof(Vector2),
            typeof(float),
            typeof(Vector2),
            typeof(PhysicsHit2D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.ShapeCast),
            typeof(bool),
            typeof(uint),
            typeof(QueryShape2D),
            typeof(Vector2),
            typeof(float),
            typeof(Vector2),
            typeof(PhysicsHit2D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.Depenetration),
            typeof(Vector2),
            typeof(QueryShape2D),
            typeof(Vector2),
            typeof(float),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );

        AssertPublicStaticMethod(
            typeof(Physics2D.Physics2D),
            nameof(Physics2D.Physics2D.Depenetration),
            typeof(Vector2),
            typeof(uint),
            typeof(QueryShape2D),
            typeof(Vector2),
            typeof(float),
            typeof(float),
            typeof(PhysicsQueryFilter2D)
        );
    }

    [Fact]
    public void Rigidbody3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var body = new Rigidbody3D(TestEntity(101));

        Assert.Throws<ArgumentOutOfRangeException>(() => body.GravityScale = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.LinearDamping = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.MassOverride = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.BodyType = (BodyType)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.AddForce(new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.LinearVelocity = new Vector3(0f, float.PositiveInfinity, 0f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => body.MoveRotation(default));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.AddForceAtPosition(new Vector3(float.NaN, 0f, 0f), Vector3.Zero)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.AddForceAtPosition(Vector3.UnitX, new Vector3(0f, float.PositiveInfinity, 0f))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.AddImpulseAtPosition(new Vector3(0f, float.NaN, 0f), Vector3.Zero)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.AddImpulseAtPosition(Vector3.UnitX, new Vector3(float.NegativeInfinity, 0f, 0f))
        );
    }

    [Fact]
    public void Rigidbody2D_RejectsInvalidValuesBeforeNativeCall()
    {
        var body = new Rigidbody2D(TestEntity(102));

        Assert.Throws<ArgumentOutOfRangeException>(() => body.GravityScale = float.NegativeInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.AngularDamping = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.MassOverride = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.BodyType = (BodyType)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.Interpolation = (Interpolation)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => body.LinearVelocity = new Vector2(float.NaN, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => body.AddForce(new Vector2(float.NaN, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => body.AddTorque(float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.AddForceAtPosition(new Vector2(float.NaN, 0f), Vector2.Zero)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.AddForceAtPosition(Vector2.UnitX, new Vector2(0f, float.PositiveInfinity))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.AddImpulseAtPosition(new Vector2(float.NaN, 0f), Vector2.Zero)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            body.AddImpulseAtPosition(Vector2.UnitX, new Vector2(float.NegativeInfinity, 0f))
        );
    }

    [Fact]
    public void Collider3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var box = new BoxCollider3D(TestEntity(103));
        var sphere = new SphereCollider(TestEntity(104));
        var capsule = new CapsuleCollider3D(TestEntity(105));

        Assert.Throws<ArgumentOutOfRangeException>(() => box.Offset = new Vector3(float.NaN, 0f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => box.Friction = 2f);
        Assert.Throws<ArgumentOutOfRangeException>(() => box.Density = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => box.FrictionCombine = (CombineMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => box.HalfExtents = new Vector3(1f, -1f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => sphere.Radius = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => capsule.Radius = float.PositiveInfinity);
    }

    [Fact]
    public void Collider2D_RejectsInvalidValuesBeforeNativeCall()
    {
        var circle = new CircleCollider(TestEntity(106));
        var box = new BoxCollider2D(TestEntity(107));
        var edge = new EdgeCollider(TestEntity(108));

        Assert.Throws<ArgumentOutOfRangeException>(() => circle.Offset = new Vector2(float.NaN, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => circle.Density = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => circle.Radius = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => box.Size = new Vector2(2f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            edge.SetPoints(new[] { Vector2.Zero, new Vector2(0f, float.PositiveInfinity) })
        );
        Assert.Throws<ArgumentException>(() => edge.SetPoints(new[] { Vector2.One }));
        Assert.Throws<ArgumentException>(() => edge.SetPoints(ReadOnlySpan<Vector2>.Empty));
    }

    [Fact]
    public void EdgeColliderPointsRoundTrip()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "physics2d.edge-collider",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_physics2d_test_world_register_components",
                "acacia_entity_create",
                "acacia_collider2d_get_type",
                "acacia_edge_collider_set_points",
                "acacia_edge_collider_get_point_count",
                "acacia_edge_collider_get_points",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return; // Fresh checkout without a built runtime: nothing to probe.

        // Pin a transient world on this thread so the collider FFI reaches a
        // real entity, as TiledNavMeshTests.RegisterTiledNavMesh_RoundTrip does.
        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_physics2d_test_world_register_components());
            var edge = new EdgeCollider(NativeMethods.acacia_entity_create());
            Vector2[] points = { new(-4f, 3f), new(0f, 0f), new(4f, 0f) };

            edge.SetPoints(points);

            Assert.Equal(ColliderShapeType2D.Edge, edge.ShapeType);
            Assert.Equal(3, edge.PointCount);
            Assert.Equal(points, edge.GetPoints());

            edge.SetPoints(points.AsSpan(1));

            Assert.Equal(2, edge.PointCount);
            Assert.Equal(points[1..], edge.GetPoints());
        }
        finally
        {
            byte ok = NativeTestFixtures.acacia_test_world_uninstall(worldHandle);
            Assert.NotEqual((byte)0, ok);
        }
    }

    [Fact]
    public void Physics3D_RejectsInvalidQueryValuesBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.Raycast(Vector3.Zero, Vector3.Zero, out PhysicsHit3D _, 1f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.Raycast(Vector3.Zero, Vector3.UnitX, out PhysicsHit3D _, -1f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.Raycast(
                Vector3.Zero,
                Vector3.UnitX,
                out PhysicsHit3D _,
                1f,
                new PhysicsQueryFilter3D(TriggerMode: (QueryTriggerMode3D)255)
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.SphereCast(Vector3.Zero, 0f, Vector3.UnitX, out PhysicsHit3D _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.OverlapBox(Vector3.Zero, new Vector3(1f, float.NaN, 1f), Span<PhysicsOverlap3D>.Empty)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.CheckPoint(new Vector3(float.NaN, 0f, 0f))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.PointInside(new Vector3(0f, float.PositiveInfinity, 0f))
        );
        Assert.Throws<ArgumentException>(() => Physics3D.Physics3D.Depenetration(default, Vector3.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.Depenetration(QueryShape3D.Sphere(0.5f), new Vector3(float.NaN, 0f, 0f))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.Depenetration(QueryShape3D.Sphere(0.5f), Vector3.Zero, skinWidth: -0.1f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics3D.Physics3D.Depenetration(
                QueryShape3D.Sphere(0.5f),
                Vector3.Zero,
                query: new PhysicsQueryFilter3D(TriggerMode: (QueryTriggerMode3D)255)
            )
        );
    }

    [Fact]
    public void Physics2D_RejectsInvalidQueryValuesBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics2D.Physics2D.Raycast(Vector2.Zero, Vector2.Zero, out PhysicsHit2D _, 1f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics2D.Physics2D.Raycast(Vector2.Zero, Vector2.UnitX, out PhysicsHit2D _, float.NaN)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics2D.Physics2D.Raycast(
                Vector2.Zero,
                Vector2.UnitX,
                out PhysicsHit2D _,
                1f,
                new PhysicsQueryFilter2D(TriggerMode: (QueryTriggerMode2D)255)
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics2D.Physics2D.Raycast(
                Vector2.Zero,
                Vector2.UnitX,
                out PhysicsHit2D _,
                1f,
                new PhysicsQueryFilter2D(TriggerMode: (QueryTriggerMode2D)4)
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics2D.Physics2D.CircleCast(Vector2.Zero, -1f, Vector2.UnitX, out PhysicsHit2D _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics2D.Physics2D.BoxCast(Vector2.Zero, new Vector2(-1f, 1f), 0f, Vector2.UnitX, out PhysicsHit2D _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics2D.Physics2D.BoxCast(1u, Vector2.Zero, Vector2.One, float.NaN, Vector2.UnitX, out PhysicsHit2D _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Physics2D.Physics2D.OverlapBox(
                Vector2.Zero,
                new Vector2(1f, float.PositiveInfinity),
                Span<PhysicsOverlap2D>.Empty
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Physics2D.Physics2D.CheckPoint(new Vector2(float.NaN, 0f)));
    }

    [Fact]
    public void Events_Read_Returns_EventStream()
    {
        var method = typeof(Events)
            .GetMethods(BindingFlags.Public | BindingFlags.Static)
            .Single(method =>
                method.Name == nameof(Events.Read)
                && method.IsGenericMethodDefinition
                && method.GetParameters().Length == 0
            );

        var closed = method.MakeGenericMethod(typeof(TestEvent));

        Assert.Equal(typeof(EventStream<TestEvent>), closed.ReturnType);
    }

    [Fact]
    public void Collision3D_Gives_Each_Node_The_Other_Bodys_Velocity_Relative_To_Its_Own()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "physics3d.collision-dispatch",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_node_create_with_dimension",
                "acacia_node_is_node"
            )
        )
            return; // Fresh checkout without a built runtime: nothing to probe.

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            Node source = World.CreateNode(NodeDimension.D3);
            Node target = World.CreateNode(NodeDimension.D3);
            var evt = new FfiEngineEvent
            {
                EventId = EngineEventId.Physics3DCollision,
                Phase = (byte)EngineEventPhase.Start,
                SourceEntity = source.Inner.Bits,
                TargetEntity = target.Inner.Bits,
                F320 = 4f,
                F321 = 0.5f,
                F322 = 0.25f,
                F323 = 0.125f,
                F324 = 1f,
                F325 = -6f,
                F326 = 2f,
            };

            var (forSource, forTarget) = EngineEventDispatcher.Collisions3D(in evt, ReadOnlySpan<byte>.Empty);

            Assert.NotNull(forSource);
            Assert.NotNull(forTarget);
            Assert.Equal(source, forSource.Value.Receiver);
            Assert.Equal(target, forSource.Value.Other);
            Assert.Equal(new Vector3(1f, -6f, 2f), forSource.Value.RelativeVelocity);
            Assert.Equal(target, forTarget.Value.Receiver);
            Assert.Equal(source, forTarget.Value.Other);
            Assert.Equal(new Vector3(-1f, 6f, -2f), forTarget.Value.RelativeVelocity);
            Assert.Equal(4f, forSource.Value.TotalNormalImpulse);
            Assert.Equal(4f, forTarget.Value.TotalNormalImpulse);
            Assert.Equal(new Vector3(0.5f, 0.25f, 0.125f), forSource.Value.TotalTangentImpulse);
            Assert.Equal(new Vector3(0.5f, 0.25f, 0.125f), forTarget.Value.TotalTangentImpulse);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }

    [Fact]
    public void Collision2D_Gives_Each_Node_The_Other_Bodys_Velocity_Relative_To_Its_Own()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "physics2d.collision-dispatch",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_node_create_with_dimension",
                "acacia_node_is_node"
            )
        )
            return; // Fresh checkout without a built runtime: nothing to probe.

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            Node source = World.CreateNode(NodeDimension.D2);
            Node target = World.CreateNode(NodeDimension.D2);
            var evt = new FfiEngineEvent
            {
                EventId = EngineEventId.Physics2DCollision,
                Phase = (byte)EngineEventPhase.Start,
                SourceEntity = source.Inner.Bits,
                TargetEntity = target.Inner.Bits,
                F320 = 4f,
                F321 = 0.5f,
                F322 = 1f,
                F323 = -6f,
            };

            var (forSource, forTarget) = EngineEventDispatcher.Collisions2D(in evt, ReadOnlySpan<byte>.Empty);

            Assert.NotNull(forSource);
            Assert.NotNull(forTarget);
            Assert.Equal(source, forSource.Value.Receiver);
            Assert.Equal(target, forSource.Value.Other);
            Assert.Equal(new Vector2(1f, -6f), forSource.Value.RelativeVelocity);
            Assert.Equal(target, forTarget.Value.Receiver);
            Assert.Equal(source, forTarget.Value.Other);
            Assert.Equal(new Vector2(-1f, 6f), forTarget.Value.RelativeVelocity);
            Assert.Equal(4f, forSource.Value.TotalNormalImpulse);
            Assert.Equal(0.5f, forTarget.Value.TotalTangentImpulse);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }

    private static void AssertPublicStaticMethod(
        Type hostType,
        string name,
        Type returnType,
        params Type[] parameterTypes
    )
    {
        var method = hostType
            .GetMethods(BindingFlags.Public | BindingFlags.Static)
            .SingleOrDefault(candidate =>
                candidate.Name == name
                && candidate.ReturnType == returnType
                && candidate.GetParameters().Select(parameter => parameter.ParameterType).SequenceEqual(parameterTypes)
            );

        Assert.NotNull(method);
    }

    private static Entity TestEntity(ulong bits) => new Entity(bits);
}
