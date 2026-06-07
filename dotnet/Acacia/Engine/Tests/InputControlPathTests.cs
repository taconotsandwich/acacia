using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputControlPathTests
{
    [Theory]
    [InlineData(Key.Comma, "Comma")]
    [InlineData(Key.Period, "Period")]
    [InlineData(Key.Slash, "Slash")]
    [InlineData(Key.Semicolon, "Semicolon")]
    [InlineData(Key.Quote, "Quote")]
    [InlineData(Key.LeftBracket, "LeftBracket")]
    [InlineData(Key.RightBracket, "RightBracket")]
    [InlineData(Key.Backslash, "Backslash")]
    [InlineData(Key.Minus, "Minus")]
    [InlineData(Key.Equals, "Equals")]
    [InlineData(Key.BackQuote, "BackQuote")]
    public void Keyboard_PunctuationKeys_MatchBackendControlNames(Key key, string expected)
    {
        Assert.Equal(expected, InputControlPath.Keyboard(key));
    }
}
