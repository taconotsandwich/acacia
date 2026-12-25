using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class Animator3DLodTests
{
    private static Entity TestEntity => new Entity(0x0000000100000001UL);

    [Fact]
    public void LodMode_MatchesTheNativeEncoding()
    {
        Assert.Equal(AnimationLodMode.View, default(AnimationLodMode));
        Assert.Equal(0, (byte)AnimationLodMode.View);
        Assert.Equal(1, (byte)AnimationLodMode.Manual);
    }

    [Fact]
    public void LodMode_RejectsUndefinedValuesBeforeNativeCall()
    {
        var animator = new Animator3D(TestEntity);

        Assert.Throws<ArgumentOutOfRangeException>(() => animator.LodMode = (AnimationLodMode)2);
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.LodMode = (AnimationLodMode)255);
    }
}
