using Acacia.Engine.Input;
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
    [InlineData(Key.BracketLeft, "BracketLeft")]
    [InlineData(Key.BracketRight, "BracketRight")]
    [InlineData(Key.Backslash, "Backslash")]
    [InlineData(Key.Minus, "Minus")]
    [InlineData(Key.Equal, "Equal")]
    [InlineData(Key.Backquote, "Backquote")]
    public void Keyboard_PunctuationKeys_MatchBackendControlNames(Key key, string expected)
    {
        using var world = NativeInputWorld.Install();
        Assert.Equal("Keyboard/" + expected, InputControlPath.Of(key).ToString());
    }
}
