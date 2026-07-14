
using Xunit;

namespace Acacia.Engine.Tests;

// W7: top-level AcaciaScript (must be partial because the SG emits
// field-accessor code into a generated partial). Previously the test
// nested this inside `MarshalHelperTests` and got away with it because
// the SG was not being run against the test assembly; the test csproj
// now references the SG as an Analyzer (matching Acacia.Engine.csproj),
// which surfaces ACACIA005 (nested AcaciaScript types) and ACACIA004
// (serialized field on non-partial class). The type is `internal` so
// the SG-emitted serializer can reference it by qualified name.
internal partial class MarshalHelperTestBehaviour : AcaciaScript
{
    public int Value { get; set; }
}

public class MarshalHelperTests : IDisposable
{
    public void Dispose()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
    }

    [Fact]
    public void Alloc_And_GetBehaviour_RoundTrip()
    {
        var behaviour = new MarshalHelperTestBehaviour { Value = 42 };
        var handle = MarshalHelper.Alloc(behaviour);

        var retrieved = MarshalHelper.GetBehaviour(handle) as MarshalHelperTestBehaviour;
        Assert.NotNull(retrieved);
        Assert.Equal(42, retrieved!.Value);

        MarshalHelper.Free(handle);
    }

    [Fact]
    public void GetBehaviour_Zero_Returns_Null()
    {
        Assert.Null(MarshalHelper.GetBehaviour(0));
    }

    [Fact]
    public void Free_Zero_Does_Not_Throw()
    {
        MarshalHelper.Free(0);
    }

    [Fact]
    public void PlayExitDrainsHandlesMissingFromActiveRegistry()
    {
        PlayModeRuntime.InvokeExit();
        ulong handle = MarshalHelper.Alloc(new MarshalHelperTestBehaviour());

        Assert.Equal(1, MarshalHelper.AllocatedCount);
        PlayModeRuntime.InvokeExit();

        Assert.Null(MarshalHelper.GetBehaviour(handle));
        Assert.Equal(0, MarshalHelper.AllocatedCount);
        Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
    }
}
