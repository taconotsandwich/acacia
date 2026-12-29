using System.Numerics;
using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;

public class Transform2DPoseTests
{
    [Fact]
    public void Transform2D_ExposesPoseParityWithTransform3D()
    {
        PropertyInfo? localPose = typeof(Transform2D).GetProperty(nameof(Transform2D.LocalPose));
        PropertyInfo? worldPose = typeof(Transform2D).GetProperty(nameof(Transform2D.WorldPose));
        MethodInfo? setWorldPose = typeof(Transform2D).GetMethod(
            nameof(Transform2D.SetWorldPose),
            new[] { typeof(NodePose2D) }
        );

        Assert.NotNull(localPose);
        Assert.Equal(typeof(NodePose2D), localPose!.PropertyType);
        Assert.True(localPose.CanRead && localPose.CanWrite);

        Assert.NotNull(worldPose);
        Assert.Equal(typeof(NodePose2D), worldPose!.PropertyType);
        Assert.True(worldPose.CanRead && worldPose.CanWrite);

        Assert.NotNull(setWorldPose);
        Assert.NotNull(typeof(Transform2D).GetProperty(nameof(Transform2D.Right)));
        Assert.NotNull(typeof(Transform2D).GetProperty(nameof(Transform2D.Up)));
        Assert.NotNull(typeof(Transform2D).GetMethod(nameof(Transform2D.LookAt), [typeof(Vector2)]));
        Assert.NotNull(typeof(Transform2D).GetMethod(nameof(Transform2D.MoveLocal), [typeof(Vector2)]));
        Assert.NotNull(typeof(Transform2D).GetMethod(nameof(Transform2D.MoveWorld), [typeof(Vector2)]));
        Assert.NotNull(typeof(Transform2D).GetMethod(nameof(Transform2D.RotateLocal), [typeof(float)]));
        Assert.NotNull(typeof(Transform2D).GetMethod(nameof(Transform2D.RotateWorld), [typeof(float)]));
        Assert.NotNull(typeof(Transform2D).GetMethod(nameof(Transform2D.TransformPoint), [typeof(Vector2)]));
        Assert.NotNull(typeof(Transform2D).GetMethod(nameof(Transform2D.InverseTransformPoint), [typeof(Vector2)]));
        Assert.NotNull(typeof(Transform2D).GetMethod(nameof(Transform2D.TransformDirection), [typeof(Vector2)]));
        Assert.NotNull(
            typeof(Transform2D).GetMethod(nameof(Transform2D.InverseTransformDirection), [typeof(Vector2)])
        );
        Assert.NotNull(
            typeof(Transform2D).GetMethod(
                nameof(Transform2D.Teleport),
                [typeof(Vector2), typeof(float), typeof(Vector2)]
            )
        );
    }

    [Fact]
    public void Transform2D_SetWorldPose_RejectsInvalidPoseBeforeNativeCall()
    {
        NativeComponentCache.ClearForTests();
        var transform = Transform2D.For(new Entity(0x0000000100000020UL));

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            transform.SetWorldPose(new NodePose2D(new Vector2(float.NaN, 0f), 0f, Vector2.One))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            transform.LocalPose = new NodePose2D(Vector2.Zero, float.PositiveInfinity, Vector2.One)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            transform.WorldPose = new NodePose2D(Vector2.Zero, 0f, new Vector2(1f, float.NaN))
        );
    }
}
