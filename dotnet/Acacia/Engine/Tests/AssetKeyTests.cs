using Xunit;

namespace Acacia.Engine.Tests;

public class AssetKeyTests
{
    private sealed class UnregisteredAsset : Asset { }

    [Theory]
    [InlineData("")]
    [InlineData("   ")]
    public void Resolve_RejectsEmptyKeyBeforeNativeDispatch(string key)
    {
        Assert.Throws<ArgumentException>(() => Assets.Resolve<TextAsset>(key));
    }

    [Fact]
    public void Resolve_RejectsNullKeyBeforeNativeDispatch()
    {
        Assert.Throws<ArgumentNullException>(() => Assets.Resolve<TextAsset>(null!));
    }

    [Fact]
    public void Resolve_RejectsUnregisteredWrapperBeforeNativeDispatch()
    {
        var error = Assert.Throws<InvalidOperationException>(() =>
            Assets.Resolve<UnregisteredAsset>("project://assets/story.txt")
        );
        Assert.Contains(nameof(UnregisteredAsset), error.Message);
    }
}
