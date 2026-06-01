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
        var clip3D = new AnimationClip3D(id, handle: 2);

        Assert.Equal(id, clip2D.Id);
        Assert.Equal(id, clip3D.Id);
    }
}
