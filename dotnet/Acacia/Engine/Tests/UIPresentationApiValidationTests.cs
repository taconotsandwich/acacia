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
        // These numbers are the engine's own property ids for reachable event
        // subjects (CSS transitions and control changes). UiPropertyId.g.cs is
        // generated from the property registries, so this pin is the managed
        // half of the lock: the generator may not renumber a subject.
        Assert.Equal(7u, (uint)UiPropertyId.ZIndex);
        Assert.Equal(30u, (uint)UiPropertyId.RowGap);
        Assert.Equal(31u, (uint)UiPropertyId.ColumnGap);
        Assert.Equal(60u, (uint)UiPropertyId.Width);
        Assert.Equal(93u, (uint)UiPropertyId.MarginLeft);
        Assert.Equal(150u, (uint)UiPropertyId.BackgroundColor);
        Assert.Equal(153u, (uint)UiPropertyId.BackgroundPosition);
        Assert.Equal(321u, (uint)UiPropertyId.AcaciaMaterial);
        Assert.Equal(1000u, (uint)UiPropertyId.Text);
        Assert.Equal(1001u, (uint)UiPropertyId.Value);
        Assert.Equal(1002u, (uint)UiPropertyId.SelectedIndex);
        Assert.Equal(1003u, (uint)UiPropertyId.SelectedKeys);
        Assert.Equal(1051u, (uint)UiPropertyId.TextSelection);
    }

    [Fact]
    public void PropertyIdsAreUniqueAndNeverZero()
    {
        uint[] ids = Enum.GetValues<UiPropertyId>().Select(id => (uint)id).ToArray();
        Assert.Equal(ids.Length, ids.Distinct().Count());
        Assert.DoesNotContain(0u, ids);

        // Retired and non-event identifiers stay absent from the public enum.
        Assert.DoesNotContain(1u, ids);
        Assert.DoesNotContain(28u, ids);
        Assert.DoesNotContain(151u, ids);
        Assert.DoesNotContain(192u, ids);
        Assert.DoesNotContain(193u, ids);
        Assert.DoesNotContain(460u, ids);
        Assert.DoesNotContain(1010u, ids);
        Assert.DoesNotContain(1017u, ids);
        Assert.DoesNotContain(1018u, ids);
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
