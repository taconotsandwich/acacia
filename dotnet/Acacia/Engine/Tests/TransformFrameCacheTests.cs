using Xunit;

namespace Acacia.Engine.Tests;

public class TransformFrameCacheTests
{
    [Fact]
    public void TransformFrameCache_ReadsQueued2DAnd3DWrites()
    {
        TransformFrameCache.Discard();
        var entity2D = new Entity { Bits = 0x0000000100000100UL };
        var entity3D = new Entity { Bits = 0x0000000100000200UL };
        var transform2D = new FfiTransform2D
        {
            Position = new Vec2 { X = 3f, Y = 4f },
            Rotation = 0.5f,
            Scale = new Vec2 { X = 2f, Y = 2f },
        };
        var transform3D = new FfiTransform3D
        {
            Position = new Vec3 { X = 1f, Y = 2f, Z = 3f },
            Rotation = new Quat { X = 0f, Y = 0f, Z = 0f, W = 1f },
            Scale = new Vec3 { X = 1f, Y = 2f, Z = 3f },
        };

        Assert.False(TransformFrameCache.TryQueueLocal2D(entity2D, transform2D));
        Assert.False(TransformFrameCache.TryQueueLocal3D(entity3D, transform3D));

        TransformFrameCache.Begin();
        try
        {
            Assert.True(TransformFrameCache.TryQueueLocal2D(entity2D, transform2D));
            Assert.True(TransformFrameCache.TryQueueLocal3D(entity3D, transform3D));

            Assert.True(TransformFrameCache.TryReadLocal2D(entity2D, out var cached2D));
            Assert.Equal(3f, cached2D.Position.X);
            Assert.Equal(0.5f, cached2D.Rotation);

            Assert.True(TransformFrameCache.TryReadLocal3D(entity3D, out var cached3D));
            Assert.Equal(2f, cached3D.Position.Y);
            Assert.Equal(1f, cached3D.Rotation.W);
        }
        finally
        {
            TransformFrameCache.Discard();
        }
    }

    [Fact]
    public void TransformFrameCache_SkipsQueued2DWriteWhenValueMatchesCachedLocal()
    {
        TransformFrameCache.Discard();
        var entity = new Entity { Bits = 0x0000000100000300UL };
        var transform = new FfiTransform2D
        {
            Position = new Vec2 { X = 8f, Y = 9f },
            Rotation = 1.25f,
            Scale = new Vec2 { X = 1f, Y = 1f },
        };

        TransformFrameCache.Begin();
        try
        {
            TransformFrameCache.StoreLocal2D(entity, transform);

            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, transform));
            Assert.Equal(0, TransformFrameCache.PendingLocal2DWriteCountForTests);

            var changed = transform;
            changed.Position.X = 10f;
            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, changed));
            Assert.Equal(1, TransformFrameCache.PendingLocal2DWriteCountForTests);

            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, changed));
            Assert.Equal(1, TransformFrameCache.PendingLocal2DWriteCountForTests);
        }
        finally
        {
            TransformFrameCache.Discard();
        }
    }

    [Fact]
    public void TransformFrameCache_SkipsQueued3DWriteWhenValueMatchesCachedLocal()
    {
        TransformFrameCache.Discard();
        var entity = new Entity { Bits = 0x0000000100000400UL };
        var transform = new FfiTransform3D
        {
            Position = new Vec3 { X = 1f, Y = 2f, Z = 3f },
            Rotation = new Quat { X = 0f, Y = 0f, Z = 0f, W = 1f },
            Scale = new Vec3 { X = 1f, Y = 1f, Z = 1f },
        };

        TransformFrameCache.Begin();
        try
        {
            TransformFrameCache.StoreLocal3D(entity, transform);

            Assert.True(TransformFrameCache.TryQueueLocal3D(entity, transform));
            Assert.Equal(0, TransformFrameCache.PendingLocal3DWriteCountForTests);

            var changed = transform;
            changed.Position.Z = 7f;
            Assert.True(TransformFrameCache.TryQueueLocal3D(entity, changed));
            Assert.Equal(1, TransformFrameCache.PendingLocal3DWriteCountForTests);

            Assert.True(TransformFrameCache.TryQueueLocal3D(entity, changed));
            Assert.Equal(1, TransformFrameCache.PendingLocal3DWriteCountForTests);
        }
        finally
        {
            TransformFrameCache.Discard();
        }
    }
}
