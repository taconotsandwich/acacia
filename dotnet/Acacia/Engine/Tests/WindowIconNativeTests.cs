#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Window;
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
            var refused = Assert.Throws<WindowException>(() => main.SetIcon(TextureRef.From(renderTex)));
            Assert.Equal(WindowError.UnsupportedWindowIcon, refused.Error);

            // Without the acacia-rendering resolver a texture is refused, as Cursor.SetCursor refuses it, while
            // TextureRef.Empty still restores the default.
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_disable_icon_resolver());
            refused = Assert.Throws<WindowException>(() => main.SetIcon(TextureRef.From(runtimeTex)));
            Assert.Equal(WindowError.RenderingUnavailable, refused.Error);
            main.SetIcon(TextureRef.Empty);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
