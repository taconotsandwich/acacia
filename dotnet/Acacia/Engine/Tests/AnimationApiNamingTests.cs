using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationApiNamingTests
{
    private static EntityRef TestEntity => new(new Entity { Bits = 0x0000000100000001UL });

    [Fact]
    public void Animator3D_Is_Skeletal3D_Component()
    {
        var animator = new Animator3D(TestEntity);

        Assert.IsAssignableFrom<Component>(animator);
        Assert.IsAssignableFrom<IComponent3D>(animator);
        Assert.IsNotAssignableFrom<IComponent2D>(animator);
    }

    [Fact]
    public void Animator2D_Is_Sprite2D_Component()
    {
        var animator = new Animator2D(TestEntity);

        Assert.IsAssignableFrom<Component>(animator);
        Assert.IsAssignableFrom<IComponent2D>(animator);
        Assert.IsNotAssignableFrom<IComponent3D>(animator);
    }

    [Fact]
    public void AnimationClips_Are_Dimensioned()
    {
        var id = AssetId.FromStableName("clip:test");

        var clip2D = new AnimationClip2D(id, handle: 1);
        var clip3D = new AnimationClip3DAsset(id, handle: 2);

        Assert.Equal(id, clip2D.Id);
        Assert.Equal(id, clip3D.Id);

        (Type Type, string Namespace)[] movedTypes =
        {
            (typeof(AnimationClip2D), "Acacia.Engine.Animation2D"),
            (typeof(Animator2D), "Acacia.Engine.Animation2D"),
            (typeof(Animator3D), "Acacia.Engine.Animation3D"),
            (typeof(AnimationGraph), "Acacia.Engine.Animation3D"),
            (typeof(AnimationGraphAsset), "Acacia.Engine.Animation3D"),
            (typeof(MontageHandle), "Acacia.Engine.Animation3D"),
            (typeof(RootMotionMode), "Acacia.Engine.Animation3D"),
            (typeof(AnimationCurve<float>), "Acacia.Engine.Animation"),
            (typeof(Keyframe<float>), "Acacia.Engine.Animation"),
            (typeof(InterpolationMode), "Acacia.Engine.Animation"),
            (typeof(AnimationCurveExtensions), "Acacia.Engine.Animation"),
        };
        var engineAssembly = typeof(AnimationClip3DAsset).Assembly;

        foreach ((Type type, string expectedNamespace) in movedTypes)
        {
            Assert.Equal(expectedNamespace, type.Namespace);
            Assert.Null(engineAssembly.GetType($"Acacia.Engine.{type.Name}", throwOnError: false));
        }

        Assert.Equal("Acacia.Engine", typeof(AnimationClip3DAsset).Namespace);
        Assert.Equal("Acacia.Engine.Cameras", typeof(global::Acacia.Engine.Cameras.AnimationCurve).Namespace);
    }
}
