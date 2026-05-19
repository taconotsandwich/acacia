
using Xunit;

namespace Acacia.Engine.Tests;

public class MarshalHelperTests
{
    private class TestBehaviour : AcaciaScript
    {
        public int Value { get; set; }
    }

    [Fact]
    public void Alloc_And_GetBehaviour_RoundTrip()
    {
        var behaviour = new TestBehaviour { Value = 42 };
        var handle = MarshalHelper.Alloc(behaviour);

        var retrieved = MarshalHelper.GetBehaviour(handle) as TestBehaviour;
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
}
