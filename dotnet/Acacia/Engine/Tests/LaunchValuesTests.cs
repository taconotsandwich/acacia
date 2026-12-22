using Xunit;

namespace Acacia.Engine.Tests;

public sealed class LaunchValuesTests
{
    private const string Secret = "s3cr3t-t0k3n";

    [Fact]
    public void NullArguments_AreRefused()
    {
        Assert.Equal("key", Assert.Throws<ArgumentNullException>(() => LaunchValues.TryGet(null!, out _)).ParamName);
        Assert.Equal("key", Assert.Throws<ArgumentNullException>(() => LaunchValues.Publish(null!, "1")).ParamName);
        Assert.Equal(
            "value",
            Assert.Throws<ArgumentNullException>(() => LaunchValues.Publish("net.port", null!)).ParamName
        );
    }

    [Fact]
    public void Publish_SetsTheValueTryGetReturns()
    {
        WithWorld(hasLaunchValues: true, () =>
        {
            string[] values = ["40123", "", "Zoë 木 🌳", new string('木', 5000)];
            foreach (string expected in values)
            {
                LaunchValues.Publish("player.name", expected);

                Assert.True(LaunchValues.TryGet("player.name", out string value));
                Assert.Equal(expected, value);
            }
        });
    }

    [Theory]
    [InlineData("net.port")]
    [InlineData("")]
    [InlineData(" ")]
    [InlineData("net")]
    [InlineData("net.")]
    [InlineData("Net.listen")]
    [InlineData("nét.listen")]
    public void TryGet_ReturnsFalseForAKeyWithNoValueOrNotValid(string key)
    {
        WithWorld(hasLaunchValues: true, () =>
        {
            LaunchValues.Publish("net.listen", "127.0.0.1:0");

            Assert.False(LaunchValues.TryGet(key, out string value));
            Assert.Equal(string.Empty, value);
        });
    }

    [Fact]
    public void TryGet_ReturnsFalseForAKeyHoldingALoneSurrogate()
    {
        WithWorld(hasLaunchValues: true, () =>
        {
            Assert.False(LaunchValues.TryGet("net.\ud800", out string value));
            Assert.Equal(string.Empty, value);
        });
    }

    [Theory]
    [InlineData("")]
    [InlineData("token")]
    [InlineData("Inspect.token")]
    public void Publish_RefusesAKeyThatIsNotValid(string key)
    {
        WithWorld(hasLaunchValues: true, () =>
        {
            var error = Assert.Throws<ArgumentException>(() => LaunchValues.Publish(key, Secret));
            Assert.Contains(
                $"launch key \"{key}\" is not valid: a key is two or more segments joined by `.`",
                error.Message
            );
            Assert.DoesNotContain(Secret, error.ToString());
        });
    }

    [Fact]
    public void Publish_RefusesAKeyHoldingALoneSurrogate()
    {
        WithWorld(hasLaunchValues: true, () =>
        {
            var error = Assert.Throws<ArgumentException>(() => LaunchValues.Publish("net.\ud800", Secret));
            Assert.Contains("is not valid", error.Message);
            Assert.DoesNotContain(Secret, error.ToString());
        });
    }

    [Theory]
    [InlineData("\n")]
    [InlineData("\0")]
    [InlineData("\u0085")]
    public void Publish_RefusesAControlCharacterAndKeepsTheValue(string control)
    {
        WithWorld(hasLaunchValues: true, () =>
        {
            LaunchValues.Publish("inspect.token", "old");

            var error = Assert.Throws<ArgumentException>(() => LaunchValues.Publish("inspect.token", Secret + control));
            Assert.Contains("the value of launch key `inspect.token` holds a control character", error.Message);
            Assert.DoesNotContain(Secret, error.ToString());
            Assert.True(LaunchValues.TryGet("inspect.token", out string value));
            Assert.Equal("old", value);
        });
    }

    [Fact]
    public void Publish_RefusesAValueHoldingALoneSurrogateWithoutNamingIt()
    {
        var error = Assert.Throws<ArgumentException>(() => LaunchValues.Publish("inspect.token", Secret + "\ud800"));

        Assert.Equal("value", error.ParamName);
        Assert.Null(error.InnerException);
        Assert.DoesNotContain(Secret, error.ToString());
        Assert.DoesNotContain("D800", error.ToString(), StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void AWorldWithoutLaunchValues_HasNoneAndRefusesToPublish()
    {
        WithWorld(hasLaunchValues: false, () =>
        {
            Assert.False(LaunchValues.TryGet("inspect.token", out string value));
            Assert.Equal(string.Empty, value);

            var error = Assert.Throws<InvalidOperationException>(() => LaunchValues.Publish("inspect.token", Secret));
            Assert.Contains("LaunchValues resource not found", error.Message);
            Assert.DoesNotContain(Secret, error.ToString());
        });
    }

    private static void WithWorld(bool hasLaunchValues, Action test)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "launch-values",
                "acacia_launch_values_get",
                "acacia_launch_values_publish",
                "acacia_launch_values_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong world = NativeMethods.acacia_launch_values_test_world_install((byte)(hasLaunchValues ? 1 : 0));
        Assert.NotEqual(0ul, world);
        try
        {
            test();
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
