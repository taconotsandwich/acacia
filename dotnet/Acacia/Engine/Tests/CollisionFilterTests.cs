using Acacia.Engine.Physics;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public class CollisionFilterTests
{
    [Fact]
    public void BothFiltersMustAcceptTheOtherMembership()
    {
        var player = new CollisionFilter(1u, 0x80000002u);
        var enemy = new CollisionFilter(0x80000000u, 1u);
        Assert.True(player.Allows(enemy));
        Assert.True(enemy.Allows(player));
        Assert.False(player.Allows(enemy with { Mask = 2u }));
        Assert.False(player.Allows(enemy with { Membership = 0u }));
        Assert.True(CollisionFilter.Default.Allows(CollisionFilter.Default));
    }

    [Fact]
    public void MaskConstructionPreservesAll32Bits()
    {
        Assert.Equal(0x80000000u, PhysicsLayerMask.GetMask(31).Value);
        Assert.Equal(new RenderLayerMask(0x80000000u), RenderLayerMask.GetMask(31));
        Assert.Equal(RenderLayerMask.None, RenderLayerMask.NamesToMask());
        Assert.Equal(0u, PhysicsLayerMask.None.Value);
        Assert.Equal(uint.MaxValue, RenderLayerMask.All.Value);
    }

    [Fact]
    public void AnUnsetFilterReadsAsTheDefault()
    {
        Assert.Equal(CollisionFilter.Default, default(CollisionFilter));
        Assert.Equal(CollisionFilter.Default, new CollisionFilter());
        Assert.Equal(CollisionFilter.Default.GetHashCode(), default(CollisionFilter).GetHashCode());
        Assert.Equal(PhysicsLayerMask.Default, default(CollisionFilter).Membership);
        Assert.Equal(PhysicsLayerMask.All, default(CollisionFilter).Mask);
        CollisionFilter deaf = new(PhysicsLayerMask.Default, PhysicsLayerMask.None);
        Assert.Equal(PhysicsLayerMask.None, deaf.Mask);
        Assert.NotEqual(CollisionFilter.Default, deaf);
    }
}
