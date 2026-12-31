#nullable enable
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ContinuationScheduler")]
public sealed class WindowIconNativeTests : IDisposable
{
    private static readonly string[] IconExports =
    [
        "acacia_test_world_install",
        "acacia_test_world_uninstall",
        "acacia_test_window_backend_install",
        "acacia_test_window_backend_disable_icon_resolver",
        "acacia_window_set_icon_by_id",
        "acacia_runtime_texture_create",
        "acacia_runtime_texture_destroy",
        "acacia_runtime_render_texture_create",
        "acacia_runtime_render_texture_destroy",
        "acacia_error_get_last",
        "acacia_error_clear",
    ];

    public WindowIconNativeTests()
    {
        ContinuationScheduler.Clear();
    }

    public void Dispose()
    {
        ContinuationScheduler.Clear();
    }

    [Fact]
    public void SetIconAcceptsRuntimeAndEmptyTexturesAndRefusesRenderOrMissingRendering()
    {
        if (!NativeFfiFixture.IsAvailable("window.desktop.set-icon", IconExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;

            using var runtimeTex = new RuntimeTexture(4, 4, TextureFormat.Rgba8UnormSrgb);
            using var renderTex = new RuntimeRenderTexture(4, 4, TextureFormat.Rgba8UnormSrgb);

            main.SetIcon(TextureRef.From(runtimeTex));
            main.SetIcon(TextureRef.Empty);
            Assert.Throws<InvalidOperationException>(() => main.SetIcon(TextureRef.From(renderTex)));

            // Without acacia-rendering resolver, non-empty throws PlatformNotSupportedException
            // (matching Cursor.SetCursor), while TextureRef.Empty still restores default.
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_disable_icon_resolver());
            Assert.Throws<PlatformNotSupportedException>(() => main.SetIcon(TextureRef.From(runtimeTex)));
            main.SetIcon(TextureRef.Empty);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
