using Xunit;

namespace Acacia.Engine.Tests;

public class EntityFrameCacheTests
{
    [Fact]
    public void EntityFrameCache_CachesAliveValuesForActiveFrame()
    {
        EntityFrameCache.Discard();
        var entity = new Entity { Bits = 0x0000000100000500UL };

        Assert.False(EntityFrameCache.TryReadAlive(entity, out _));

        EntityFrameCache.Begin();
        try
        {
            EntityFrameCache.StoreAlive(entity, true);

            Assert.True(EntityFrameCache.TryReadAlive(entity, out bool alive));
            Assert.True(alive);
            Assert.Equal(1, EntityFrameCache.AliveCountForTests);
        }
        finally
        {
            EntityFrameCache.End();
        }

        Assert.False(EntityFrameCache.TryReadAlive(entity, out _));
    }

    [Fact]
    public void EntityFrameCache_NestedFramesClearOnlyAfterOuterEnd()
    {
        EntityFrameCache.Discard();
        var entity = new Entity { Bits = 0x0000000100000600UL };

        EntityFrameCache.Begin();
        EntityFrameCache.Begin();
        try
        {
            EntityFrameCache.StoreAlive(entity, false);
            Assert.True(EntityFrameCache.TryReadAlive(entity, out bool alive));
            Assert.False(alive);

            EntityFrameCache.End();
            Assert.True(EntityFrameCache.TryReadAlive(entity, out alive));
            Assert.False(alive);
        }
        finally
        {
            EntityFrameCache.Discard();
        }
    }
}
