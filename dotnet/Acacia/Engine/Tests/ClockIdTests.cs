using Xunit;

namespace Acacia.Engine.Tests;

public class ClockIdTests
{
    [Fact]
    public void BuiltInClocksReadBackTheirNames()
    {
        Assert.Equal(Time.GameClock, ClockId.Game.ToString());
        Assert.Equal(Time.RealClock, ClockId.Real.ToString());
        Assert.True(ClockId.Game.IsGame);
        Assert.False(ClockId.Game.IsReal);
        Assert.True(ClockId.Real.IsReal);
        Assert.False(ClockId.Real.IsGame);
    }

    [Fact]
    public void TheDefaultClockIsTheGameClock()
    {
        Assert.Equal(ClockId.Game, default(ClockId));
        Assert.Equal(Time.GameClock, default(ClockId).ToString());
    }

    [Fact]
    public void ClocksAreEqualByName()
    {
        Assert.Equal(ClockId.Game, new ClockId("game"));
        Assert.Equal(ClockId.Real, new ClockId("real"));
        Assert.Equal(new ClockId("ui"), new ClockId("ui"));
        Assert.Equal(new ClockId("ui").GetHashCode(), new ClockId("ui").GetHashCode());
        Assert.Equal(ClockId.Game.GetHashCode(), new ClockId("game").GetHashCode());
        Assert.True(new ClockId("ui") == new ClockId("ui"));
        Assert.True(new ClockId("ui") != new ClockId("UI"));
        Assert.NotEqual(ClockId.Game, ClockId.Real);
        Assert.False(ClockId.Game.Equals((object)"game"));
    }

    [Fact]
    public void ACustomClockIsNeitherBuiltIn()
    {
        var clock = new ClockId("cutscene");
        Assert.Equal("cutscene", clock.ToString());
        Assert.False(clock.IsGame);
        Assert.False(clock.IsReal);
    }

    [Fact]
    public void ANameOfSixtyFourBytesIsAClock()
    {
        string longest = new('a', 64);
        Assert.Equal(longest, new ClockId(longest).ToString());
        string longestWide = new('\u00e9', 32);
        Assert.Equal(longestWide, new ClockId(longestWide).ToString());
    }

    [Theory]
    [InlineData("")]
    [InlineData(" ui")]
    [InlineData("ui ")]
    [InlineData("\tui")]
    [InlineData("u\ni")]
    [InlineData("u\u007fi")]
    [InlineData("u\u0085i")]
    public void ANameRustRefusesIsRefused(string name)
    {
        Assert.Throws<ArgumentException>(() => new ClockId(name));
    }

    [Fact]
    public void ANameOverSixtyFourBytesIsRefused()
    {
        Assert.Throws<ArgumentException>(() => new ClockId(new string('a', 65)));
        Assert.Throws<ArgumentException>(() => new ClockId(new string('\u00e9', 33)));
    }

    [Fact]
    public void ANullNameIsRefused()
    {
        Assert.Throws<ArgumentNullException>(() => new ClockId(null!));
    }
}
