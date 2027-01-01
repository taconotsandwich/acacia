using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UIPresentationApiValidationTests
{
    [Fact]
    public void ActionIdsUseStableUtf8Fnv1aHashing()
    {
        Assert.Equal(0xc2cbd863u, UIActionId.FromName("play").Value);
        Assert.Equal(UIActionId.FromName("play"), UIActionId.FromName("play"));
        Assert.NotEqual(UIActionId.FromName("play"), UIActionId.FromName("load"));
        Assert.False(UIActionId.FromName("play").IsNone);
        Assert.True(UIActionId.None.IsNone);
    }

    [Fact]
    public void PropertyIdsPinTheEngineNumbering()
    {
        // These numbers are the engine's own property ids for reachable event
        // subjects (CSS transitions and control changes). UIPropertyId.g.cs is
        // generated from the property registries, so this pin is the managed
        // half of the lock: the generator may not renumber a subject.
        Assert.Equal(7u, (uint)UIPropertyId.ZIndex);
        Assert.Equal(30u, (uint)UIPropertyId.RowGap);
        Assert.Equal(31u, (uint)UIPropertyId.ColumnGap);
        Assert.Equal(60u, (uint)UIPropertyId.Width);
        Assert.Equal(93u, (uint)UIPropertyId.MarginLeft);
        Assert.Equal(150u, (uint)UIPropertyId.BackgroundColor);
        Assert.Equal(153u, (uint)UIPropertyId.BackgroundPosition);
        Assert.Equal(321u, (uint)UIPropertyId.AcaciaMaterial);
        Assert.Equal(1000u, (uint)UIPropertyId.Text);
        Assert.Equal(1001u, (uint)UIPropertyId.Value);
        Assert.Equal(1002u, (uint)UIPropertyId.SelectedIndex);
        Assert.Equal(1003u, (uint)UIPropertyId.SelectedKeys);
        Assert.Equal(1051u, (uint)UIPropertyId.TextSelection);
    }

    [Fact]
    public void PropertyIdsAreUniqueAndNeverZero()
    {
        uint[] ids = Enum.GetValues<UIPropertyId>().Select(id => (uint)id).ToArray();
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
        Assert.ThrowsAny<ArgumentException>(() => UIActionId.FromName(action!));
    }

    [Theory]
    [InlineData(0f)]
    [InlineData(-1f)]
    [InlineData(float.PositiveInfinity)]
    [InlineData(float.NaN)]
    public void TextScaleRejectsNoFiniteNumberAboveZeroBeforeNativeCall(float scale)
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => UIMediaPreferences.TextScale = scale);
    }

    [Fact]
    public void ACollectionKeyIsEitherAWholeNumberOrAText()
    {
        UICollectionKey number = new UICollectionKey.Integer(7);
        UICollectionKey text = new UICollectionKey.Text("7");
        Assert.Equal(UICollectionKeyKind.Integer, number.Kind);
        Assert.Equal(UICollectionKeyKind.Text, text.Kind);
        Assert.NotEqual(number, text);
        Assert.Equal(number, new UICollectionKey.Integer(7));
        Assert.Equal(text, new UICollectionKey.Text("7"));
        Assert.Equal(number, UIValueCodec.DecodeCollectionKey(UIValueCodec.EncodeCollectionKey(number)));
        Assert.Equal(text, UIValueCodec.DecodeCollectionKey(UIValueCodec.EncodeCollectionKey(text)));
        Assert.Throws<ArgumentNullException>(() => UIValueCodec.EncodeCollectionKey(null!));
    }

    [Fact]
    public void ATextPositionIsNeverNegative()
    {
        var field = new Element(new Entity(1), new Entity(2));
        Assert.Throws<ArgumentOutOfRangeException>(() => field.SetTextSelection(-1, 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => field.SetTextSelection(0, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => field.SetTextRanges([new(-1, 0, "")]));
        Assert.Throws<ArgumentOutOfRangeException>(() => field.SetTextRanges([new(0, -1, "")]));
    }
}
