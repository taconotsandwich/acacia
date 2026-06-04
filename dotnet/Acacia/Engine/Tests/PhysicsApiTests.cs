using System.Numerics;
using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;

public class PhysicsApiTests
{
    [Fact]
    public void PhysicsQuery3D_Defaults_To_All_Layers_And_Global_Trigger_Mode()
    {
        var query = default(PhysicsQuery3D);

        Assert.Null(query.Layers);
        Assert.Equal(uint.MaxValue, query.LayerMaskValue);
        Assert.Equal(QueryTriggerMode.UseGlobal, query.Triggers);
        Assert.False(query.HitBackfaces);
        Assert.Null(query.Ignore);
    }

    [Fact]
    public void PhysicsQuery3D_Uses_Explicit_Layer_Mask_Value()
    {
        var query = new PhysicsQuery3D(
            (LayerMask)0x0000_0004u,
            QueryTriggerMode.Only,
            HitBackfaces: true);

        Assert.Equal(0x0000_0004u, query.LayerMaskValue);
        Assert.Equal(QueryTriggerMode.Only, query.Triggers);
        Assert.True(query.HitBackfaces);
    }

    [Fact]
    public void Physics3D_Raycast_Overloads_Expose_PhysicsQuery3D()
    {
        AssertPublicStaticMethod(
            typeof(Physics3D),
            nameof(Physics3D.Raycast),
            typeof(bool),
            typeof(Vector3),
            typeof(Vector3),
            typeof(PhysicsHit3D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQuery3D));

        AssertPublicStaticMethod(
            typeof(Physics3D),
            nameof(Physics3D.Raycast),
            typeof(bool),
            typeof(Ray),
            typeof(PhysicsHit3D).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQuery3D));

        AssertPublicStaticMethod(
            typeof(Physics3D),
            nameof(Physics3D.Raycast),
            typeof(int),
            typeof(Vector3),
            typeof(Vector3),
            typeof(Span<PhysicsHit3D>),
            typeof(float),
            typeof(PhysicsQuery3D));

        AssertPublicStaticMethod(
            typeof(Physics3D),
            nameof(Physics3D.Raycast),
            typeof(int),
            typeof(Ray),
            typeof(Span<PhysicsHit3D>),
            typeof(float),
            typeof(PhysicsQuery3D));
    }

    [Fact]
    public void Physics3D_Overlap_And_Check_Overloads_Expose_PhysicsQuery3D()
    {
        AssertPublicStaticMethod(
            typeof(Physics3D),
            nameof(Physics3D.OverlapSphere),
            typeof(PhysicsOverlap3D[]),
            typeof(Vector3),
            typeof(float),
            typeof(PhysicsQuery3D));

        AssertPublicStaticMethod(
            typeof(Physics3D),
            nameof(Physics3D.OverlapBox),
            typeof(PhysicsOverlap3D[]),
            typeof(Vector3),
            typeof(Vector3),
            typeof(Quaternion),
            typeof(PhysicsQuery3D));

        AssertPublicStaticMethod(
            typeof(Physics3D),
            nameof(Physics3D.CheckCapsule),
            typeof(bool),
            typeof(Vector3),
            typeof(Vector3),
            typeof(float),
            typeof(PhysicsQuery3D));
    }

    [Fact]
    public void Events_Read_Returns_EventStream()
    {
        var method = typeof(Events)
            .GetMethods(BindingFlags.Public | BindingFlags.Static)
            .Single(method => method.Name == nameof(Events.Read)
                && method.IsGenericMethodDefinition
                && method.GetParameters().Length == 0);

        var closed = method.MakeGenericMethod(typeof(TestEvent));

        Assert.Equal(typeof(EventStream<TestEvent>), closed.ReturnType);
    }

    private static void AssertPublicStaticMethod(Type hostType, string name, Type returnType, params Type[] parameterTypes)
    {
        var method = hostType
            .GetMethods(BindingFlags.Public | BindingFlags.Static)
            .SingleOrDefault(candidate =>
                candidate.Name == name
                && candidate.ReturnType == returnType
                && candidate.GetParameters()
                    .Select(parameter => parameter.ParameterType)
                    .SequenceEqual(parameterTypes));

        Assert.NotNull(method);
    }

}
