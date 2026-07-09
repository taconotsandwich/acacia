using Xunit;

namespace Acacia.Engine.Tests;

public class ApplicationApiTests
{
    [Fact]
    public void TryOpenUrl_RejectsRelativeUrl()
    {
        Assert.False(Application.TryOpenUrl("relative/path", out string error));
        Assert.Equal("URL must be absolute.", error);
    }

    [Fact]
    public void OpenUrl_ThrowsForRelativeUrl()
    {
        InvalidOperationException ex = Assert.Throws<InvalidOperationException>(() =>
            Application.OpenUrl("relative/path"));
        Assert.Equal("URL must be absolute.", ex.Message);
    }
}
