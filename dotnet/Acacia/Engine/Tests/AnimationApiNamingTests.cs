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
    public void AnimationClips_Name_Their_Domains()
    {
        var id = AssetId.FromStableName("clip:test");

        var spriteClip = new SpriteAnimationClipAsset(id, handle: 1);
        var clip3D = new AnimationClipAsset(id, handle: 2);

        Assert.Equal(id, spriteClip.Id);
        Assert.Equal(id, clip3D.Id);

        (Type Type, string Namespace)[] movedTypes =
        {
            (typeof(SpriteAnimationClipAsset), "Acacia.Engine.Animation2D"),
            (typeof(Animator2D), "Acacia.Engine.Animation2D"),
            (typeof(Animator3D), "Acacia.Engine.Animation3D"),
            (typeof(AnimationGraph), "Acacia.Engine.Animation3D"),
            (typeof(AnimationGraphAsset), "Acacia.Engine.Animation3D"),
            (typeof(AnimationPlayback), "Acacia.Engine.Animation3D"),
            (typeof(SlotReplacement), "Acacia.Engine.Animation3D"),
            (typeof(PlaybackHandle), "Acacia.Engine.Animation"),
            (typeof(PlaybackOwner), "Acacia.Engine.Animation"),
            (typeof(PlaybackResult), "Acacia.Engine.Animation"),
            (typeof(PlaybackContribution), "Acacia.Engine.Animation"),
            (typeof(PlaybackStop), "Acacia.Engine.Animation"),
            (typeof(PlaybackStatus), "Acacia.Engine.Animation"),
            (typeof(RootMotionMode), "Acacia.Engine.Animation3D"),
            (typeof(Curve<float>), "Acacia.Engine"),
            (typeof(CurveKey<float>), "Acacia.Engine"),
            (typeof(CurveInterpolation), "Acacia.Engine"),
            (typeof(CurveExtensions), "Acacia.Engine"),
        };
        var engineAssembly = typeof(AnimationClipAsset).Assembly;

        foreach ((Type type, string expectedNamespace) in movedTypes)
        {
            Assert.Equal(expectedNamespace, type.Namespace);
            if (expectedNamespace != "Acacia.Engine")
                Assert.Null(engineAssembly.GetType($"Acacia.Engine.{type.Name}", throwOnError: false));
        }
        Assert.Equal("Acacia.Engine", typeof(Ease).Namespace);

        Assert.Equal("Acacia.Engine.Animation3D", typeof(AnimationClipAsset).Namespace);
    }
}
