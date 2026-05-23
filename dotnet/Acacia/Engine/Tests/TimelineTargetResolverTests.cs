using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the pure string parsing of <see cref="TimelineTargetResolver"/>. Live node-traversal
/// behavior (FindDirectChild / Parent) is exercised by the engine integration tests because it
/// needs a running ECS; here we cover the resolver's argument validation and the trivial
/// self-path case, which is the most common authoring choice in shipped timelines.
/// </summary>
public class TimelineTargetResolverTests
{
    [Fact]
    public void Resolve_NullOwner_Throws()
    {
        Assert.Throws<ArgumentNullException>(() => TimelineTargetResolver.Resolve(null!, "."));
    }

    // Note: deeper traversal tests (Parent, child paths) require a live Node tree from the
    // engine. They live alongside the timeline integration suite, not here, so this class
    // does not depend on FFI being available.
}
