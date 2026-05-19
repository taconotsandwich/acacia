using System.Numerics;
using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;

public class PhysicsApiTests
{
    [Fact]
    public void PhysicsQuery_Defaults_To_All_Layers_And_Global_Trigger_Mode()
    {
        var query = default(PhysicsQuery);

        Assert.Null(query.Layers);
        Assert.Equal(uint.MaxValue, query.LayerMaskValue);
        Assert.Equal(QueryTriggerMode.UseGlobal, query.Triggers);
        Assert.False(query.HitBackfaces);
        Assert.Null(query.Ignore);
    }

    [Fact]
    public void PhysicsQuery_Uses_Explicit_Layer_Mask_Value()
    {
        var query = new PhysicsQuery(
            (LayerMask)0x0000_0004u,
            QueryTriggerMode.Only,
            HitBackfaces: true);

        Assert.Equal(0x0000_0004u, query.LayerMaskValue);
        Assert.Equal(QueryTriggerMode.Only, query.Triggers);
        Assert.True(query.HitBackfaces);
    }

    [Fact]
    public void Physics_Raycast_Overloads_Expose_PhysicsQuery()
    {
        AssertPublicStaticMethod(
            nameof(Physics.Raycast),
            typeof(bool),
            typeof(Vector3),
            typeof(Vector3),
            typeof(PhysicsHit).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQuery));

        AssertPublicStaticMethod(
            nameof(Physics.Raycast),
            typeof(bool),
            typeof(Ray),
            typeof(PhysicsHit).MakeByRefType(),
            typeof(float),
            typeof(PhysicsQuery));

        AssertPublicStaticMethod(
            nameof(Physics.Raycast),
            typeof(int),
            typeof(Vector3),
            typeof(Vector3),
            typeof(Span<PhysicsHit>),
            typeof(float),
            typeof(PhysicsQuery));

        AssertPublicStaticMethod(
            nameof(Physics.Raycast),
            typeof(int),
            typeof(Ray),
            typeof(Span<PhysicsHit>),
            typeof(float),
            typeof(PhysicsQuery));
    }

    [Fact]
    public void Physics_Overlap_And_Check_Overloads_Expose_PhysicsQuery()
    {
        AssertPublicStaticMethod(
            nameof(Physics.OverlapSphere),
            typeof(PhysicsOverlap[]),
            typeof(Vector3),
            typeof(float),
            typeof(PhysicsQuery));

        AssertPublicStaticMethod(
            nameof(Physics.OverlapBox),
            typeof(PhysicsOverlap[]),
            typeof(Vector3),
            typeof(Vector3),
            typeof(Quaternion),
            typeof(PhysicsQuery));

        AssertPublicStaticMethod(
            nameof(Physics.CheckCapsule),
            typeof(bool),
            typeof(Vector3),
            typeof(Vector3),
            typeof(float),
            typeof(PhysicsQuery));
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

    private static void AssertPublicStaticMethod(string name, Type returnType, params Type[] parameterTypes)
    {
        var method = typeof(Physics)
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
