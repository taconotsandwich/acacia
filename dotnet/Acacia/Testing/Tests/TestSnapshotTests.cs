using System.Text.Json;
using System.Text.Json.Serialization;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed class TestSnapshotTests
{
    [Fact]
    public void SelectedStatePreservesNestedValuesAndExactIntegersWithoutReflection()
    {
        var commands = new List<JsonElement>();
        var snapshots = new TestSnapshots(commands.Add);
        snapshots.Match("state", new Dictionary<string, object?>
        {
            ["health"] = 42,
            ["frame"] = ulong.MaxValue,
            ["items"] = new object?[] { "sword", null, new Dictionary<string, int> { ["durability"] = 9 } },
        }, absoluteTolerance: 0.01, file: "Case.cs", line: 12);

        JsonElement command = Assert.Single(commands);
        Assert.Equal("match_snapshot", command.GetProperty("op").GetString());
        Assert.Equal(ulong.MaxValue, command.GetProperty("value").GetProperty("frame").GetUInt64());
        Assert.Equal(9, command.GetProperty("value").GetProperty("items")[2].GetProperty("durability").GetInt32());
        Assert.Equal(0.01, command.GetProperty("tolerance").GetProperty("absolute").GetDouble());
        Assert.Equal(12, command.GetProperty("source").GetProperty("line").GetInt32());
    }

    [Fact]
    public void CustomTypesUseGeneratedJsonMetadataAndRejectImplicitReflection()
    {
        var commands = new List<JsonElement>();
        var snapshots = new TestSnapshots(commands.Add);
        snapshots.Match("state", new SelectedState(17, "shield"), SnapshotJsonContext.Default.SelectedState);
        Assert.Equal(17, Assert.Single(commands).GetProperty("value").GetProperty("Health").GetInt32());
        Assert.Throws<ArgumentException>(() => snapshots.Match("anonymous", new { Health = 17 }));
        Assert.Single(commands);
    }

    [Fact]
    public void FrameComparisonOptionsSerializeAndInvalidTolerancesDoNotEnqueue()
    {
        var commands = new List<JsonElement>();
        var snapshots = new TestSnapshots(commands.Add);
        snapshots.MatchFrame("frame", channelDelta: 2, changedPixelRatio: 0.01);
        JsonElement compare = Assert.Single(commands).GetProperty("compare");
        Assert.Equal(2, compare.GetProperty("channel_delta").GetByte());
        Assert.Equal(0.01, compare.GetProperty("changed_pixel_ratio").GetDouble());
        Assert.Throws<ArgumentOutOfRangeException>(() => snapshots.Match("invalid", 1, absoluteTolerance: double.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => snapshots.MatchFrame("invalid", changedPixelRatio: 1.1));
        Assert.Single(commands);
    }
}

internal sealed record SelectedState(int Health, string Equipment);

[JsonSerializable(typeof(SelectedState))]
internal sealed partial class SnapshotJsonContext : JsonSerializerContext { }
