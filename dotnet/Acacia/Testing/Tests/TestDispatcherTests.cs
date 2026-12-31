using System.Text;
using System.Text.Json;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed class TestDispatcherTests
{
    [Fact]
    public unsafe void DiscoveryUsesCachedUtf8ResponseUntilTheNextRequest()
    {
        var dispatcher = new TestDispatcher([
            TestExecutionTests.Definition(() =>
                throw new InvalidOperationException("Discovery must not construct a fixture.")
            ),
        ]);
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
        JsonElement options = descriptor.GetProperty("options");
        Assert.Equal(JsonValueKind.Null, options.GetProperty("fixed_delta").ValueKind);
        Assert.Equal("", options.GetProperty("plan").GetString());
        Assert.Equal("", options.GetProperty("instance").GetString());
    }

    [Fact]
    public void DiscoveryWritesThePlanAndTheInstanceTheTestTakesThePlaceOf()
    {
        using JsonDocument document = Discover(new TestOptions { Plan = "duel", Instance = "client" });
        JsonElement test = Assert.Single(document.RootElement.GetProperty("tests").EnumerateArray());
        Assert.Equal("duel", test.GetProperty("options").GetProperty("plan").GetString());
        Assert.Equal("client", test.GetProperty("options").GetProperty("instance").GetString());
    }

    [Fact]
    public void DiscoveryWritesHowManyInstancesTheTestMayRunAtOneTime()
    {
        using JsonDocument document = Discover(new TestOptions { MaxInstances = 12 });
        JsonElement test = Assert.Single(document.RootElement.GetProperty("tests").EnumerateArray());
        Assert.Equal(12UL, test.GetProperty("options").GetProperty("max_instances").GetUInt64());
    }

    [Theory]
    [InlineData("duel", "")]
    [InlineData("", "client")]
    public void APlanWithoutItsInstanceIsRefusedWhenTheTestIsDiscovered(string plan, string instance)
    {
        ArgumentException error = Assert.Throws<ArgumentException>(() =>
            Discover(new TestOptions { Plan = plan, Instance = instance })
        );
        Assert.Equal(
            "A test takes the place of one game of a plan: set both Plan and Instance, or neither "
                + $"(Plan \"{plan}\", Instance \"{instance}\").",
            error.Message
        );
    }

    [Fact]
    public void InvalidBufferAndEmptyCacheHaveDistinctErrors()
    {
        var dispatcher = new TestDispatcher([]);
        Assert.Equal(TestDispatcher.InvalidBuffer, dispatcher.Dispatch(0, 4, 0, 0));
        Assert.Equal(TestDispatcher.NoPendingResponse, dispatcher.Dispatch(0, 0, 0, 0));
    }

    [Fact]
    public void DiscoveryWritesNonFiniteParametersAsNamedLiterals()
    {
        object?[] parameters =
        [
            double.NaN,
            double.PositiveInfinity,
            double.NegativeInfinity,
            float.NaN,
            float.PositiveInfinity,
            float.NegativeInfinity,
            1.5,
            2.5f,
        ];
        using JsonDocument document = Discover(new TestOptions(), parameters);
        JsonElement descriptor = Assert.Single(document.RootElement.GetProperty("tests").EnumerateArray());
        Assert.Equal(
            ["NaN", "Infinity", "-Infinity", "NaN", "Infinity", "-Infinity"],
            descriptor.GetProperty("parameters").EnumerateArray().Take(6).Select(value => value.GetString())
        );
        Assert.Equal(1.5, descriptor.GetProperty("parameters")[6].GetDouble());
        Assert.Equal(2.5, descriptor.GetProperty("parameters")[7].GetDouble());
    }

    private static unsafe JsonDocument Discover(TestOptions options, params object?[] parameters)
    {
        var dispatcher = new TestDispatcher([
            new TestCaseDefinition(
                new TestDescriptor("case", "case", "tests/Case.cs", 1, options, [], parameters),
                () => throw new InvalidOperationException("Discovery must not construct a fixture.")
            ),
        ]);
        byte[] request = Encoding.UTF8.GetBytes("{\"op\":\"discover\"}");
        int required;
        fixed (byte* input = request)
            required = dispatcher.Dispatch((nint)input, request.Length, 0, 0);
        byte[] response = new byte[required];
        fixed (byte* output = response)
            Assert.Equal(required, dispatcher.Dispatch(0, 0, (nint)output, required));
        return JsonDocument.Parse(response);
    }
}
