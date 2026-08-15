using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UIPresentationApiValidationTests
{
    [Fact]
    public void ActionIdsUseStableUtf8Fnv1aHashing()
    {
        Assert.Equal(0xa5e8570db713b763UL, UiActionId.From("play").Value);
        Assert.Equal(UiActionId.From("play"), UiActionId.From("play"));
        Assert.NotEqual(UiActionId.From("play"), UiActionId.From("load"));
        Assert.False(UiActionId.From("play").IsNone);
        Assert.True(UiActionId.None.IsNone);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("   ")]
    public void ActionIdsRejectMissingActions(string? action)
    {
        Assert.ThrowsAny<ArgumentException>(() => UiActionId.From(action!));
    }
}
