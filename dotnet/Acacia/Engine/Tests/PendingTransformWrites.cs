using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Checks the engine calls whose native side reads world poses. Each must hand
/// the transform writes the callback made before it to the native world first.
/// </summary>
internal static class PendingTransformWrites
{
    /// <summary>
    /// Runs each call in a callback with a pending write to <paramref name="entity"/>
    /// and asserts that it commits the write. The commit throws, so no call
    /// reaches native code.
    /// </summary>
    internal static void AssertCommittedBy(Entity entity, params Action[] calls)
    {
        var pose = new FfiTransform3D { Position = new Vec3 { X = 5f } };
        foreach (Action call in calls)
        {
            var committed = new OperationCanceledException();
            TransformFrameCache.Discard();
            EntityFrameCache.Discard();
            TransformFrameCache.FlushOverrideForTests = (_, local3D) =>
            {
                Assert.Equal(5f, Assert.Contains(entity.Bits, local3D).Position.X);
                throw committed;
            };
            try
            {
                TransformFrameCache.Begin();
                EntityFrameCache.Begin();
                EntityFrameCache.StoreAlive(entity, true);
                Assert.True(TransformFrameCache.TryQueueLocal3D(entity, pose));
                Assert.Same(committed, Assert.Throws<OperationCanceledException>(call));
            }
            finally
            {
                TransformFrameCache.FlushOverrideForTests = null;
                TransformFrameCache.Discard();
                EntityFrameCache.Discard();
            }
        }
    }
}
