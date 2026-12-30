using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public class ApplicationApiTests
{
    [Fact]
    public void FramePolicyApi_IsTypedAndStatic()
    {
        PropertyInfo? updateMode = typeof(Application).GetProperty(nameof(Application.UpdateMode));
        PropertyInfo? renderMode = typeof(Application).GetProperty(nameof(Application.RenderMode));

        Assert.NotNull(updateMode);
        Assert.Equal(typeof(FrameUpdateMode), updateMode!.PropertyType);
        Assert.True(updateMode.CanRead);
        Assert.True(updateMode.CanWrite);
        Assert.NotNull(renderMode);
        Assert.Equal(typeof(FrameRenderMode), renderMode!.PropertyType);
        Assert.True(renderMode.CanRead);
        Assert.True(renderMode.CanWrite);

        foreach (
            string methodName in new[]
            {
                nameof(Application.RequestUpdate),
                nameof(Application.RequestRender),
                nameof(Application.RequestFrame),
            }
        )
        {
            MethodInfo? method = typeof(Application).GetMethod(methodName, BindingFlags.Public | BindingFlags.Static);
            Assert.NotNull(method);
            Assert.Equal(typeof(void), method!.ReturnType);
            Assert.Empty(method.GetParameters());
        }
    }

    [Fact]
    public void TargetFrameRate_IsAStaticReadWriteInt()
    {
        PropertyInfo? property = typeof(Application).GetProperty(
            nameof(Application.TargetFrameRate),
            BindingFlags.Public | BindingFlags.Static
        );

        Assert.NotNull(property);
        Assert.Equal(typeof(int), property!.PropertyType);
        Assert.True(property.CanRead);
        Assert.True(property.CanWrite);
    }

    [Theory]
    [InlineData(nameof(Application.NativeLibraryDirectory))]
    [InlineData(nameof(Application.NativeResourceDirectory))]
    public void NativePayloadDirectoryProperties_ArePublicStaticStrings(string propertyName)
    {
        PropertyInfo? property = typeof(Application).GetProperty(
            propertyName,
            BindingFlags.Public | BindingFlags.Static
        );

        Assert.NotNull(property);
        Assert.Equal(typeof(string), property!.PropertyType);
        Assert.True(property.CanRead);
        Assert.False(property.CanWrite);
    }

    [Fact]
    public void NativePayloadDirectoryProperties_ReturnPlatformAppropriateValues()
    {
        string libraryDirectory = Application.NativeLibraryDirectory;
        string resourceDirectory = Application.NativeResourceDirectory;

#if ACACIA_BROWSER
        Assert.Equal(string.Empty, libraryDirectory);
        Assert.Equal(string.Empty, resourceDirectory);
#else
        Assert.True(Path.IsPathFullyQualified(libraryDirectory), libraryDirectory);
        Assert.True(Path.IsPathFullyQualified(resourceDirectory), resourceDirectory);
#endif
    }

    [Fact]
    public void ReadNativeDirectory_MarshalsPackagedPlayerPath()
    {
        const string expected = "/Applications/Alias.app/Contents/Frameworks";

        string actual = Application.ReadNativeDirectory(NativeString(expected));

        Assert.Equal(expected, actual);
    }

    [Fact]
    public void ReadNativeDirectory_PreservesNonexistentEditorPlayPayloadPath()
    {
        string expected = Path.Combine(
            Path.GetTempPath(),
            Guid.NewGuid().ToString("N"),
            "state",
            "projects",
            "alias-key",
            "editor",
            "play-native-payload"
        );
        Assert.False(Directory.Exists(expected));

        string actual = Application.ReadNativeDirectory(NativeString(expected));

        Assert.Equal(expected, actual);
        Assert.False(Directory.Exists(expected));
    }

    [Fact]
    public void ReadNativeDirectory_PreservesMultibyteUtf8Path()
    {
        const string expected = "/專案/Alias/模型/Frameworks";

        string actual = Application.ReadNativeDirectory(NativeString(expected));

        Assert.Equal(expected, actual);
    }

    [Fact]
    public void ReadNativeDirectory_RejectsInvalidUtf8()
    {
        byte[] invalidUtf8 = { 0xC3, 0x28 };

        Assert.Throws<DecoderFallbackException>(() => Application.ReadNativeDirectory(NativeBytes(invalidUtf8)));
    }

    [Fact]
    public void ReadNativeDirectory_ReturnsEmptyStringForEmptyNativeValue()
    {
        string actual = Application.ReadNativeDirectory(static (_, _) => 0);

        Assert.Equal(string.Empty, actual);
    }

    [Fact]
    public void ReadNativeDirectory_RejectsNativeFailureAndContractMismatch()
    {
        Assert.Throws<InvalidOperationException>(() => Application.ReadNativeDirectory(static (_, _) => int.MinValue));

        int calls = 0;
        Assert.Throws<InvalidOperationException>(() =>
            Application.ReadNativeDirectory((_, _) => ++calls == 1 ? -3 : 2)
        );

        calls = 0;
        Assert.Throws<InvalidOperationException>(() =>
            Application.ReadNativeDirectory((_, _) => ++calls == 1 ? -3 : -3)
        );
    }

    [Fact]
    public void Application_DoesNotExposeMainWindow()
    {
        Assert.Null(typeof(Application).GetProperty("MainWindow", BindingFlags.Public | BindingFlags.Static));
    }

    [Fact]
    public void TryOpenUrl_RejectsRelativeAndNullUrl()
    {
        Assert.False(Application.TryOpenUrl("relative/path", out string error));
        Assert.Equal("URL must be absolute.", error);

        Assert.False(Application.TryOpenUrl((string)null!, out string nullError));
        Assert.Equal("URL must be absolute.", nullError);

        Assert.False(Application.TryOpenUrl(new Uri("relative/path", UriKind.Relative), out string uriError));
        Assert.Equal("URL must be absolute.", uriError);
    }

    [Fact]
    public void OpenUrl_ThrowsForRelativeUrl()
    {
        InvalidOperationException ex = Assert.Throws<InvalidOperationException>(() =>
            Application.OpenUrl("relative/path")
        );
        Assert.Equal("URL must be absolute.", ex.Message);
    }

    [Fact]
    public void TryOpenUrlCore_RoutesAbsoluteUrlsToNativeOpenerAndMapsErrors()
    {
        string? seen = null;
        Assert.True(
            Application.TryOpenUrlCore(
                "custom+scheme://open/42",
                url =>
                {
                    seen = url;
                    return (StatusCode.Ok, string.Empty);
                },
                out string okError
            )
        );
        Assert.Equal("custom+scheme://open/42", seen);
        Assert.Equal(string.Empty, okError);

        Assert.False(
            Application.TryOpenUrlCore(
                "https://example.com",
                static _ => (StatusCode.Unsupported, string.Empty),
                out string unsupportedError
            )
        );
        Assert.Equal("Opening external URLs is not supported by this runtime.", unsupportedError);

        Assert.False(
            Application.TryOpenUrlCore(
                "https://example.com",
                static _ => (StatusCode.InternalError, "no handler"),
                out string detailError
            )
        );
        Assert.Equal("no handler", detailError);
    }

    private static Func<IntPtr, int, int> NativeString(string value) =>
        NativeBytes(RuntimeReferenceGuards.StrictUtf8.GetBytes(value));

    private static Func<IntPtr, int, int> NativeBytes(byte[] bytes)
    {
        return (outBuffer, outCapacity) =>
        {
            if (outCapacity < 0)
                return int.MinValue;
            if (bytes.Length == 0)
                return 0;
            if (outBuffer == IntPtr.Zero || outCapacity < bytes.Length)
                return -bytes.Length;

            Marshal.Copy(bytes, 0, outBuffer, bytes.Length);
            return bytes.Length;
        };
    }
}
