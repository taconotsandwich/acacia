using System.Numerics;
using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;

public class TransformBatchApiTests
{
    [Fact]
    public void Transform3D_BulkHelpers_AreNotPublic()
    {
        AssertNoPublicStaticMethod(
            typeof(Transform3D),
            nameof(Transform3D.GetLocalPositions),
            typeof(void),
            typeof(ReadOnlySpan<Transform3D>),
            typeof(Span<Vector3>)
        );

        AssertNoPublicStaticMethod(
            typeof(Transform3D),
            nameof(Transform3D.SetLocalPositions),
            typeof(void),
            typeof(ReadOnlySpan<Transform3D>),
            typeof(ReadOnlySpan<Vector3>)
        );

        AssertNoPublicStaticMethod(
            typeof(Transform3D),
            nameof(Transform3D.GetWorldPositions),
            typeof(void),
            typeof(ReadOnlySpan<Transform3D>),
            typeof(Span<Vector3>)
        );

        AssertNoPublicStaticMethod(
            typeof(Transform3D),
            nameof(Transform3D.GetWorldRotations),
            typeof(void),
            typeof(ReadOnlySpan<Transform3D>),
            typeof(Span<Quaternion>)
        );
    }

    [Fact]
    public void Transform2D_BulkHelpers_AreNotPublic()
    {
        AssertNoPublicStaticMethod(
            typeof(Transform2D),
            nameof(Transform2D.GetLocalPositions),
            typeof(void),
            typeof(ReadOnlySpan<Transform2D>),
            typeof(Span<Vector2>)
        );

        AssertNoPublicStaticMethod(
            typeof(Transform2D),
            nameof(Transform2D.SetLocalPositions),
            typeof(void),
            typeof(ReadOnlySpan<Transform2D>),
            typeof(ReadOnlySpan<Vector2>)
        );

        AssertNoPublicStaticMethod(
            typeof(Transform2D),
            nameof(Transform2D.GetLocalRotations),
            typeof(void),
            typeof(ReadOnlySpan<Transform2D>),
            typeof(Span<float>)
        );

        AssertNoPublicStaticMethod(
            typeof(Transform2D),
            nameof(Transform2D.SetLocalRotations),
            typeof(void),
            typeof(ReadOnlySpan<Transform2D>),
            typeof(ReadOnlySpan<float>)
        );

        AssertNoPublicStaticMethod(
            typeof(Transform2D),
            nameof(Transform2D.GetWorldPositions),
            typeof(void),
            typeof(ReadOnlySpan<Transform2D>),
            typeof(Span<Vector2>)
        );

        AssertNoPublicStaticMethod(
            typeof(Transform2D),
            nameof(Transform2D.GetWorldRotations),
            typeof(void),
            typeof(ReadOnlySpan<Transform2D>),
            typeof(Span<float>)
        );
    }

    [Fact]
    public void Transform3D_BatchApis_RejectInvalidInputsBeforeNativeCall()
    {
        NativeComponentCache.ClearForTests();
        var transform = Transform3D.For(new Entity { Bits = 0x0000000100000010UL });
        var transforms = new[] { transform };

        Assert.Throws<ArgumentException>(() => Transform3D.GetLocalPositions(transforms, Array.Empty<Vector3>()));
        Assert.Throws<ArgumentException>(() => Transform3D.SetLocalPositions(transforms, Array.Empty<Vector3>()));
        Assert.Throws<ArgumentException>(() => Transform3D.GetWorldPositions(transforms, Array.Empty<Vector3>()));
        Assert.Throws<ArgumentException>(() => Transform3D.GetWorldRotations(transforms, Array.Empty<Quaternion>()));
        Assert.Throws<ArgumentException>(() =>
            Transform3D.GetLocalPositions(new Transform3D[] { null! }, new Vector3[1])
        );
        Assert.Throws<ArgumentException>(() =>
            Transform3D.SetLocalPositions(new Transform3D[] { null! }, new Vector3[1])
        );
    }

    [Fact]
    public void Transform2D_BatchApis_RejectInvalidInputsBeforeNativeCall()
    {
        NativeComponentCache.ClearForTests();
        var transform = Transform2D.For(new Entity { Bits = 0x0000000100000020UL });
        var transforms = new[] { transform };

        Assert.Throws<ArgumentException>(() => Transform2D.GetLocalPositions(transforms, Array.Empty<Vector2>()));
        Assert.Throws<ArgumentException>(() => Transform2D.SetLocalPositions(transforms, Array.Empty<Vector2>()));
        Assert.Throws<ArgumentException>(() => Transform2D.GetLocalRotations(transforms, Array.Empty<float>()));
        Assert.Throws<ArgumentException>(() => Transform2D.SetLocalRotations(transforms, Array.Empty<float>()));
        Assert.Throws<ArgumentException>(() => Transform2D.GetWorldPositions(transforms, Array.Empty<Vector2>()));
        Assert.Throws<ArgumentException>(() => Transform2D.GetWorldRotations(transforms, Array.Empty<float>()));
        Assert.Throws<ArgumentException>(() =>
            Transform2D.GetLocalPositions(new Transform2D[] { null! }, new Vector2[1])
        );
        Assert.Throws<ArgumentException>(() =>
            Transform2D.SetLocalRotations(new Transform2D[] { null! }, new float[1])
        );
    }

    private static void AssertNoPublicStaticMethod(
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

        Assert.Null(method);
    }
}
