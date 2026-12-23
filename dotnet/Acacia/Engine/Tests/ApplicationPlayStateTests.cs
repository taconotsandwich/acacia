using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("Acacia HTTP")]
public class ApplicationPlayStateTests : IDisposable
{
    public ApplicationPlayStateTests() => PlayModeRuntime.ResetManagedPlayForTests();

    public void Dispose() => PlayModeRuntime.ResetManagedPlayForTests();

    [Fact]
    public void IsPlaying_TracksManagedPlayGateIndependentlyOfTimeScale()
    {
        Assert.False(Application.IsPlaying);
        ManagedServiceStartGate.BeginGeneration(() => true, static () => { });
        Assert.True(Application.IsPlaying);

        ManagedServiceStartGate.BlockAndWait();
        Assert.False(Application.IsPlaying);
    }
}
