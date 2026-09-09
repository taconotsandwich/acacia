using System.Text;
using System.Text.Json;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed class TestDispatcherTests
{
    [Fact]
    public unsafe void DiscoveryUsesCachedUtf8ResponseUntilTheNextRequest()
    {
        var dispatcher = new TestDispatcher([TestExecutionTests.Definition(() =>
            throw new InvalidOperationException("Discovery must not construct a fixture."))]);
        byte[] request = Encoding.UTF8.GetBytes("{\"op\":\"discover\"}");
        int required;
        fixed (byte* input = request)
            required = dispatcher.Dispatch((nint)input, request.Length, 0, 0);
        Assert.True(required > 0);
        byte[] response = new byte[required];
        fixed (byte* output = response)
        {
            Assert.Equal(required, dispatcher.Dispatch(0, 0, (nint)output, required - 1));
            Assert.All(response, value => Assert.Equal(0, value));
            Assert.Equal(required, dispatcher.Dispatch(0, 0, (nint)output, required));
        }
        using JsonDocument document = JsonDocument.Parse(response);
        JsonElement descriptor = Assert.Single(document.RootElement.GetProperty("tests").EnumerateArray());
        Assert.Equal("csharp", descriptor.GetProperty("language").GetString());
        Assert.Equal(JsonValueKind.Null, descriptor.GetProperty("options").GetProperty("fixed_delta_secs").ValueKind);
        Assert.Equal(Encoding.UTF8.GetString(response), dispatcher.DispatchJson("{\"op\":\"discover\"}"));
    }

    [Fact]
    public void InvalidBufferAndEmptyCacheHaveDistinctErrors()
    {
        var dispatcher = new TestDispatcher([]);
        Assert.Equal(TestDispatcher.InvalidBuffer, dispatcher.Dispatch(0, 4, 0, 0));
        Assert.Equal(TestDispatcher.NoPendingResponse, dispatcher.Dispatch(0, 0, 0, 0));
    }
}
