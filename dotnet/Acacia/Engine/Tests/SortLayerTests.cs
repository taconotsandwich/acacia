using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public class SortLayerTests
{
    [Fact]
    public void SortLayersAndOrdersCompareAsTheirRawValues()
    {
        Assert.True(new SortLayer(0).CompareTo(new SortLayer(1)) < 0);
        Assert.True(new SortLayer(byte.MaxValue).CompareTo(new SortLayer(1)) > 0);
        Assert.True(new SortOrder(-1).CompareTo(new SortOrder(0)) < 0);
        Assert.True(new SortOrder(short.MinValue).CompareTo(new SortOrder(short.MaxValue)) < 0);
        Assert.Equal(0, new SortOrder(7).CompareTo(new SortOrder(7)));
    }

    [Fact]
    public void SortLayersAndOrdersConvertToAndFromTheirRawValues()
    {
        SortLayer layer = (byte)3;
        SortOrder order = (short)-12;
        Assert.Equal(new SortLayer(3), layer);
        Assert.Equal(new SortOrder(-12), order);
        Assert.Equal((byte)3, (byte)layer);
        Assert.Equal((short)-12, (short)order);
        Assert.Equal(new SortLayer(0), default(SortLayer));
        Assert.Equal(new SortOrder(0), default(SortOrder));
    }
}
