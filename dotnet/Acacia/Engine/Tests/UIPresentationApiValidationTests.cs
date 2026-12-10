using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UIPresentationApiValidationTests
{
    [Fact]
    public void ActionIdsUseStableUtf8Fnv1aHashing()
    {
        Assert.Equal(0xc2cbd863u, UiActionId.From("play").Value);
        Assert.Equal(UiActionId.From("play"), UiActionId.From("play"));
        Assert.NotEqual(UiActionId.From("play"), UiActionId.From("load"));
        Assert.False(UiActionId.From("play").IsNone);
        Assert.True(UiActionId.None.IsNone);
    }

    [Fact]
    public void PropertyIdsPinTheEngineNumbering()
    {
        // These numbers are the engine's own property ids. UiPropertyId.g.cs is
        // generated from the style property registry, so this pin is the
        // managed half of the lock: the generator may not renumber a longhand,
        // and a new one inserted anywhere renumbers nothing.
        Assert.Equal(1u, (uint)UiPropertyId.Display);
        Assert.Equal(7u, (uint)UiPropertyId.ZIndex);
        Assert.Equal(29u, (uint)UiPropertyId.AlignContent);
        Assert.Equal(30u, (uint)UiPropertyId.RowGap);
        Assert.Equal(31u, (uint)UiPropertyId.ColumnGap);
        Assert.Equal(44u, (uint)UiPropertyId.GridAutoColumns);
        Assert.Equal(45u, (uint)UiPropertyId.GridAutoRows);
        Assert.Equal(46u, (uint)UiPropertyId.GridAutoFlow);
        Assert.Equal(60u, (uint)UiPropertyId.Width);
        Assert.Equal(66u, (uint)UiPropertyId.BoxSizing);
        Assert.Equal(67u, (uint)UiPropertyId.AspectRatio);
        Assert.Equal(93u, (uint)UiPropertyId.MarginLeft);
        Assert.Equal(150u, (uint)UiPropertyId.BackgroundColor);
        Assert.Equal(193u, (uint)UiPropertyId.TransitionProperty);
        Assert.Equal(321u, (uint)UiPropertyId.AcaciaMaterial);
    }

    [Fact]
    public void PropertyIdsAreUniqueAndNeverZero()
    {
        uint[] ids = Enum.GetValues<UiPropertyId>().Select(id => (uint)id).ToArray();
        Assert.Equal(ids.Length, ids.Distinct().Count());
        Assert.DoesNotContain(0u, ids);

        // A retired identifier is never handed to another longhand.
        Assert.DoesNotContain(28u, ids);
        Assert.DoesNotContain(192u, ids);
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
