using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A binder whose <c>Apply</c> throws does not stop the flush: every other pending blend is
/// applied, the queue is cleared, and then the failure is rethrown.
/// </summary>
public sealed class TimelineBlendFlushTests : IDisposable
{
    private const string IntensityPath = "Lamp.Intensity";

    private readonly Dictionary<EntityRef, float> _intensity = new();

    public TimelineBlendFlushTests() => TimelineBlendCoordinator.ResetForTests();

    public void Dispose() => TimelineBlendCoordinator.ResetForTests();

    [Fact]
    public void ThrowingApply_StillAppliesTheOthersClearsAndRethrowsItsException()
    {
        var failure = new InvalidOperationException("apply failed");
        var healthy = new TimelineStoreBinder<float>(IntensityPath, _intensity);
        TimelineBlendCoordinator.PostFloat(default, "Broken.Value", 1f, 1f, new ThrowingBinder(failure));
        TimelineBlendCoordinator.PostFloat(default, IntensityPath, 2f, 1f, healthy);

        var thrown = Assert.Throws<InvalidOperationException>(TimelineBlendCoordinator.Flush);

        Assert.Same(failure, thrown);
        Assert.Equal(new[] { 2f }, healthy.Writes);
        Assert.Equal(0, TimelineBlendCoordinator.PendingPoolCount);
    }

    [Fact]
    public void ThrowingApply_LeavesNoStaleSumsForTheNextFrame()
    {
        var throwing = new ThrowingBinder(new InvalidOperationException("apply failed"));
        var healthy = new TimelineStoreBinder<float>(IntensityPath, _intensity);
        TimelineBlendCoordinator.PostFloat(default, "Broken.Value", 1f, 1f, throwing);
        TimelineBlendCoordinator.PostFloat(default, IntensityPath, 10f, 1f, healthy);
        Assert.Throws<InvalidOperationException>(TimelineBlendCoordinator.Flush);
        throwing.Throws = false;

        TimelineBlendCoordinator.PostFloat(default, IntensityPath, 4f, 1f, healthy);
        TimelineBlendCoordinator.Flush();

        Assert.Equal(4f, _intensity[default]);
    }

    [Fact]
    public void SeveralThrowingApplies_AreRethrownTogether()
    {
        var first = new InvalidOperationException("first");
        var second = new InvalidOperationException("second");
        TimelineBlendCoordinator.PostFloat(default, "Broken.First", 1f, 1f, new ThrowingBinder(first));
        TimelineBlendCoordinator.PostFloat(default, "Broken.Second", 1f, 1f, new ThrowingBinder(second));

        var thrown = Assert.Throws<AggregateException>(TimelineBlendCoordinator.Flush);

        Assert.Equal(new Exception[] { first, second }, thrown.InnerExceptions);
        Assert.Equal(0, TimelineBlendCoordinator.PendingPoolCount);
    }

    private sealed class ThrowingBinder(Exception failure) : ITrackBinder<float>
    {
        public bool Throws = true;

        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public void Apply(EntityRef entity, float value)
        {
            if (Throws)
                throw failure;
        }
    }
}
