using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public class TextureFromImageTests
{
    [Fact]
    public void FromImage_DecodesBytesIntoAnSrgbTextureByDefault()
    {
        var method = typeof(RuntimeTexture).GetMethod(
            nameof(RuntimeTexture.FromImage),
            [typeof(ReadOnlySpan<byte>), typeof(bool)]
        )!;
        Assert.True(method.IsStatic);
        Assert.Equal(typeof(RuntimeTexture), method.ReturnType);
        Assert.Equal(true, method.GetParameters()[1].DefaultValue);
    }

    [Fact]
    public void FromImage_RejectsEmptyBytesBeforeNativeCall()
    {
        var error = Assert.Throws<ArgumentException>(() => RuntimeTexture.FromImage(ReadOnlySpan<byte>.Empty));
        Assert.Equal("data", error.ParamName);
        error = Assert.Throws<ArgumentException>(() => RuntimeTexture.FromImage(Array.Empty<byte>(), srgb: false));
        Assert.Equal("data", error.ParamName);
    }
}
