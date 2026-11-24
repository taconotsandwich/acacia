using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Retired playbacks keep no state behind their handles, so tests read results
/// from a wait taken before the playback ended.
/// </summary>
internal static class TweenWaitAssertions
{
    internal static TweenResult Settled(this ValueTask<TweenResult?> wait)
    {
        Assert.True(wait.IsCompleted, "The playback has not retired.");
        Assert.True(wait.Result.HasValue, "This wait was taken after its playback retired.");
        return wait.Result!.Value;
    }

    internal static TweenOutcome Outcome(this ValueTask<TweenResult?> wait) => wait.Settled().Outcome;
}
