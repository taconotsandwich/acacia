using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

public class TransformFrameCacheTests
{
    public TransformFrameCacheTests()
    {
        TransformFrameCache.Discard();
        TransformFrameCache.EndFailureForTests = null;
        TransformFrameCache.FlushOverrideForTests = null;
    }

    [Fact]
    public void TransformFrameCache_ReadsQueued2DAnd3DWrites()
    {
        TransformFrameCache.Discard();
        var entity2D = new Entity(0x0000000100000100UL);
        var entity3D = new Entity(0x0000000100000200UL);
        var transform2D = new FfiTransform2D
        {
            Position = new Vec2 { X = 3f, Y = 4f },
            Rotation = 0.5f,
            Scale = new Vec2 { X = 2f, Y = 2f },
        };
        var transform3D = new FfiTransform3D
        {
            Position = new Vec3
            {
                X = 1f,
                Y = 2f,
                Z = 3f,
            },
            Rotation = new Quat
            {
                X = 0f,
                Y = 0f,
                Z = 0f,
                W = 1f,
            },
            Scale = new Vec3
            {
                X = 1f,
                Y = 2f,
                Z = 3f,
            },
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
        var entity = new Entity(0x0000000100000300UL);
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
        var entity = new Entity(0x0000000100000400UL);
        var transform = new FfiTransform3D
        {
            Position = new Vec3
            {
                X = 1f,
                Y = 2f,
                Z = 3f,
            },
            Rotation = new Quat
            {
                X = 0f,
                Y = 0f,
                Z = 0f,
                W = 1f,
            },
            Scale = new Vec3
            {
                X = 1f,
                Y = 1f,
                Z = 1f,
            },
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

    [Fact]
    public void PhaseMakesSuccessfulCallbackWritesVisibleAndCoalescesOverwrite()
    {
        var entity = new Entity(0x0000000100000500UL);
        var first = new FfiTransform2D
        {
            Position = new Vec2 { X = 1f, Y = 2f },
            Rotation = 0.25f,
            Scale = new Vec2 { X = 1f, Y = 1f },
        };
        var second = first;
        second.Position.X = 9f;

        TransformFrameCache.BeginPhase();
        TransformFrameCache.Begin();
        Assert.True(TransformFrameCache.TryQueueLocal2D(entity, first));
        TransformFrameCache.End();

        TransformFrameCache.Begin();
        Assert.True(TransformFrameCache.TryReadLocal2D(entity, out FfiTransform2D visible));
        Assert.Equal(1f, visible.Position.X);
        Assert.True(TransformFrameCache.TryQueueLocal2D(entity, first));
        Assert.Equal(0, TransformFrameCache.PendingLocal2DWriteCountForTests);
        Assert.True(TransformFrameCache.TryQueueLocal2D(entity, second));
        TransformFrameCache.End();

        TransformFrameCache.Begin();
        Assert.True(TransformFrameCache.TryReadLocal2D(entity, out visible));
        Assert.Equal(9f, visible.Position.X);
        TransformFrameCache.End();
        Assert.Equal(1, TransformFrameCache.PendingPhaseLocal2DWriteCountForTests);
        TransformFrameCache.Discard();
    }

    [Fact]
    public void PhaseDiscardsOnlyFailedCallbackWrites()
    {
        var successfulEntity = new Entity(0x0000000100000600UL);
        var failedEntity = new Entity(0x0000000100000700UL);
        var transform = new FfiTransform3D
        {
            Position = new Vec3
            {
                X = 3f,
                Y = 4f,
                Z = 5f,
            },
            Rotation = new Quat { W = 1f },
            Scale = new Vec3
            {
                X = 1f,
                Y = 1f,
                Z = 1f,
            },
        };

        TransformFrameCache.BeginPhase();
        TransformFrameCache.Begin();
        Assert.True(TransformFrameCache.TryQueueLocal3D(successfulEntity, transform));
        TransformFrameCache.End();
        TransformFrameCache.Begin();
        Assert.True(TransformFrameCache.TryQueueLocal3D(failedEntity, transform));
        TransformFrameCache.DiscardCallback();

        Assert.True(TransformFrameCache.TryReadLocal3D(successfulEntity, out _));
        Assert.False(TransformFrameCache.TryReadLocal3D(failedEntity, out _));
        Assert.Equal(1, TransformFrameCache.PendingPhaseLocal3DWriteCountForTests);
        TransformFrameCache.Discard();
    }

    [Fact]
    public void NativeReadCheckpointFlushesEarlierSuccessfulCallbackWrites()
    {
        var entity = new Entity(0x0000000100000750UL);
        var secondEntity = new Entity(0x0000000100000760UL);
        var transform = new FfiTransform2D
        {
            Position = new Vec2 { X = 3f, Y = 8f },
            Rotation = 0.5f,
            Scale = new Vec2 { X = 1f, Y = 1f },
        };
        var secondTransform = transform;
        secondTransform.Position.X = 11f;
        var flushes = new List<Dictionary<ulong, FfiTransform2D>>();
        TransformFrameCache.FlushOverrideForTests = (local2D, _) =>
        {
            var flushed = new Dictionary<ulong, FfiTransform2D>();
            foreach ((ulong bits, FfiTransform2D value) in local2D)
                flushed.Add(bits, value);
            flushes.Add(flushed);
        };

        try
        {
            TransformFrameCache.BeginPhase();
            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, transform));
            TransformFrameCache.End();

            TransformFrameCache.Begin();
            Assert.False(TransformFrameCache.TryReadWorld2D(entity, out _));
            Assert.Equal([entity.Bits], flushes.Single().Keys);
            Assert.Equal(0, TransformFrameCache.PendingPhaseLocal2DWriteCountForTests);
            Assert.True(TransformFrameCache.TryQueueLocal2D(secondEntity, secondTransform));
            TransformFrameCache.End();

            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryReadLocal2D(entity, out FfiTransform2D visible));
            Assert.Equal(3f, visible.Position.X);
            Assert.True(TransformFrameCache.TryReadLocal2D(secondEntity, out visible));
            Assert.Equal(11f, visible.Position.X);
            Assert.False(TransformFrameCache.TryReadWorld2D(entity, out _));
            Assert.Equal(2, flushes.Count);
            Assert.Equal([secondEntity.Bits], flushes[1].Keys);
            TransformFrameCache.End();

            TransformFrameCache.Begin();
            Assert.False(TransformFrameCache.TryReadWorld2D(entity, out _));
            Assert.Equal(2, flushes.Count);
            Assert.True(TransformFrameCache.TryReadLocal2D(entity, out visible));
            Assert.Equal(3f, visible.Position.X);
            TransformFrameCache.End();
            TransformFrameCache.EndPhase();
        }
        finally
        {
            TransformFrameCache.FlushOverrideForTests = null;
            TransformFrameCache.Discard();
        }
    }

    [Fact]
    public void FatalCallbackStillFlushesEarlierSuccessfulWrites()
    {
        var successfulEntity = new Entity(0x0000000100000800UL);
        var failedEntity = new Entity(0x0000000100000900UL);
        var transform = new FfiTransform2D
        {
            Position = new Vec2 { X = 4f, Y = 5f },
            Rotation = 0.75f,
            Scale = new Vec2 { X = 1f, Y = 1f },
        };
        var flushed = new Dictionary<ulong, FfiTransform2D>();
        TransformFrameCache.FlushOverrideForTests = (local2D, _) =>
        {
            foreach ((ulong bits, FfiTransform2D value) in local2D)
                flushed.Add(bits, value);
        };

        try
        {
            TransformFrameCache.BeginPhase();
            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryQueueLocal2D(successfulEntity, transform));
            TransformFrameCache.End();
            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryQueueLocal2D(failedEntity, transform));
            TransformFrameCache.DiscardCallback();
            var fatal = new ScriptDispatchFatalException("callback failed");

            Assert.Same(fatal, ScriptBridge.CompleteTransformPhase(fatal));
            Assert.Equal([successfulEntity.Bits], flushed.Keys);
        }
        finally
        {
            TransformFrameCache.FlushOverrideForTests = null;
            TransformFrameCache.Discard();
        }
    }

    [Fact]
    public void FatalPhaseFlushFailurePreservesCallbackFatal()
    {
        TransformFrameCache.BeginPhase();
        TransformFrameCache.FlushOverrideForTests = static (_, _) =>
            throw new ScriptDispatchFatalException("flush failed");
        var callbackFatal = new ScriptDispatchFatalException("callback failed");

        try
        {
            Assert.Same(callbackFatal, ScriptBridge.CompleteTransformPhase(callbackFatal));
        }
        finally
        {
            TransformFrameCache.FlushOverrideForTests = null;
            TransformFrameCache.Discard();
        }
    }

    [Fact]
    public void FatalPhaseFlushFailureBecomesPhaseFatal()
    {
        TransformFrameCache.BeginPhase();
        TransformFrameCache.FlushOverrideForTests = static (_, _) =>
            throw new ScriptDispatchFatalException("flush failed");

        try
        {
            Assert.IsType<ScriptDispatchFatalException>(ScriptBridge.CompleteTransformPhase(null));
        }
        finally
        {
            TransformFrameCache.FlushOverrideForTests = null;
            TransformFrameCache.Discard();
        }
    }

    [Fact]
    public void TeleportCheckpointPreservesOrderAndInvalidatesDescendantWorldCache()
    {
        var entity = new Entity(0x0000000100000950UL);
        var child = new Entity(0x0000000100000960UL);
        var pose = new FfiTransform3D
        {
            Position = new Vec3 { X = 1f },
            Rotation = new Quat { W = 1f },
            Scale = new Vec3
            {
                X = 1f,
                Y = 1f,
                Z = 1f,
            },
        };
        var flushes = new List<float>();
        TransformFrameCache.FlushOverrideForTests = (_, local3D) =>
        {
            foreach (var value in local3D.Values)
                flushes.Add(value.Position.X);
        };
        try
        {
            TransformFrameCache.BeginPhase();
            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryQueueLocal3D(entity, pose));
            TransformFrameCache.End();

            TransformFrameCache.Begin();
            pose.Position.X = 2f;
            Assert.True(TransformFrameCache.TryQueueLocal3D(entity, pose));
            TransformFrameCache.StoreWorld3D(child, pose);
            Assert.True(TransformFrameCache.TryReadWorld3D(child, out _));
            TransformFrameCache.CommitPendingWrites();
            Assert.Equal([1f, 2f], flushes);
            Assert.Equal(0, TransformFrameCache.PendingLocal3DWriteCountForTests);
            Assert.Equal(0, TransformFrameCache.PendingPhaseLocal3DWriteCountForTests);

            pose.Position.X = 10f;
            TransformFrameCache.RecordTeleport3D(entity, pose);
            Assert.True(TransformFrameCache.TryReadLocal3D(entity, out var visible));
            Assert.Equal(10f, visible.Position.X);
            Assert.False(TransformFrameCache.TryReadWorld3D(child, out _));
            Assert.True(TransformFrameCache.TryQueueLocal3D(entity, pose));
            Assert.Equal(0, TransformFrameCache.PendingLocal3DWriteCountForTests);

            pose.Position.X = 11f;
            Assert.True(TransformFrameCache.TryQueueLocal3D(entity, pose));
            TransformFrameCache.End();
            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryReadLocal3D(entity, out visible));
            Assert.Equal(11f, visible.Position.X);
            TransformFrameCache.End();
            TransformFrameCache.EndPhase();
            Assert.Equal([1f, 2f, 11f], flushes);
        }
        finally
        {
            TransformFrameCache.FlushOverrideForTests = null;
            TransformFrameCache.Discard();
        }
    }

    [Fact]
    public void CommitPendingWritesAndRecordTeleport2DPreserveWriteOrder()
    {
        var entity = new Entity(0x0000000100000041UL);
        var child = new Entity(0x0000000100000042UL);
        var pose = new FfiTransform2D
        {
            Position = new Vec2 { X = 1f },
            Rotation = 0f,
            Scale = new Vec2 { X = 1f, Y = 1f },
        };
        var flushes = new List<float>();
        TransformFrameCache.FlushOverrideForTests = (local2D, _) =>
        {
            foreach (var value in local2D.Values)
                flushes.Add(value.Position.X);
        };
        try
        {
            TransformFrameCache.BeginPhase();
            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, pose));
            TransformFrameCache.End();

            TransformFrameCache.Begin();
            pose.Position.X = 2f;
            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, pose));
            TransformFrameCache.StoreWorld2D(child, pose);
            Assert.True(TransformFrameCache.TryReadWorld2D(child, out _));
            TransformFrameCache.CommitPendingWrites();
            Assert.Equal([1f, 2f], flushes);
            Assert.Equal(0, TransformFrameCache.PendingLocal2DWriteCountForTests);
            Assert.Equal(0, TransformFrameCache.PendingPhaseLocal2DWriteCountForTests);

            pose.Position.X = 10f;
            TransformFrameCache.RecordTeleport2D(entity, pose);
            Assert.True(TransformFrameCache.TryReadLocal2D(entity, out var visible));
            Assert.Equal(10f, visible.Position.X);
            Assert.False(TransformFrameCache.TryReadWorld2D(child, out _));
            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, pose));
            Assert.Equal(0, TransformFrameCache.PendingLocal2DWriteCountForTests);

            pose.Position.X = 11f;
            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, pose));
            TransformFrameCache.End();
            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryReadLocal2D(entity, out visible));
            Assert.Equal(11f, visible.Position.X);
            TransformFrameCache.End();
            TransformFrameCache.EndPhase();
            Assert.Equal([1f, 2f, 11f], flushes);
        }
        finally
        {
            TransformFrameCache.FlushOverrideForTests = null;
            TransformFrameCache.Discard();
        }
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void WorldPoseReadCommitsTheCallbacksOwnWritesOnce(bool insidePhase)
    {
        var entity = new Entity(0x0000000100000A00UL);
        var pose2D = new FfiTransform2D
        {
            Position = new Vec2 { X = 3f, Y = 8f },
            Scale = new Vec2 { X = 1f, Y = 1f },
        };
        var pose3D = new FfiTransform3D
        {
            Position = new Vec3 { X = 5f },
            Rotation = new Quat { W = 1f },
            Scale = new Vec3
            {
                X = 1f,
                Y = 1f,
                Z = 1f,
            },
        };
        var flushes = new List<string>();
        TransformFrameCache.FlushOverrideForTests = (local2D, local3D) =>
        {
            foreach (var value in local2D.Values)
                flushes.Add($"2D {value.Position.X}");
            foreach (var value in local3D.Values)
                flushes.Add($"3D {value.Position.X}");
        };
        try
        {
            if (insidePhase)
                TransformFrameCache.BeginPhase();
            TransformFrameCache.Begin();
            Assert.True(TransformFrameCache.TryQueueLocal2D(entity, pose2D));
            Assert.False(TransformFrameCache.TryReadWorld2D(entity, out _));
            Assert.Equal(["2D 3"], flushes);

            Assert.True(TransformFrameCache.TryQueueLocal3D(entity, pose3D));
            Assert.False(TransformFrameCache.TryReadWorld3D(entity, out _));
            Assert.Equal(["2D 3", "3D 5"], flushes);
            TransformFrameCache.End();

            if (insidePhase)
            {
                TransformFrameCache.Begin();
                Assert.True(TransformFrameCache.TryReadLocal2D(entity, out var visible2D));
                Assert.Equal(3f, visible2D.Position.X);
                Assert.True(TransformFrameCache.TryReadLocal3D(entity, out var visible3D));
                Assert.Equal(5f, visible3D.Position.X);
                TransformFrameCache.End();
                TransformFrameCache.EndPhase();
            }
            Assert.Equal(["2D 3", "3D 5"], flushes);
        }
        finally
        {
            TransformFrameCache.FlushOverrideForTests = null;
            TransformFrameCache.Discard();
        }
    }

    [Fact]
    public void LocalWriteForgetsTheWorldPosesOfItsDimension()
    {
        var moved = new Entity(0x0000000100000A10UL);
        var child = new Entity(0x0000000100000A20UL);
        var pose2D = new FfiTransform2D { Position = new Vec2 { X = 1f } };
        var pose3D = new FfiTransform3D { Position = new Vec3 { X = 1f } };
        TransformFrameCache.FlushOverrideForTests = static (_, _) => { };
        try
        {
            TransformFrameCache.Begin();
            TransformFrameCache.StoreWorld2D(child, pose2D);
            TransformFrameCache.StoreWorld3D(child, pose3D);

            Assert.True(TransformFrameCache.TryQueueLocal2D(moved, pose2D));
            Assert.False(TransformFrameCache.TryReadWorld2D(child, out _));
            Assert.True(TransformFrameCache.TryReadWorld3D(child, out _));

            Assert.True(TransformFrameCache.TryQueueLocal3D(moved, pose3D));
            Assert.False(TransformFrameCache.TryReadWorld3D(child, out _));
        }
        finally
        {
            TransformFrameCache.FlushOverrideForTests = null;
            TransformFrameCache.Discard();
        }
    }
}
