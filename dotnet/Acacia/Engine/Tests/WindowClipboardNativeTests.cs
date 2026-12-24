using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ContinuationScheduler")]
public class WindowClipboardNativeTests : IDisposable
{
    private const byte Refuse = 0;
    private const byte Serve = 1;
    private const byte LoseFocus = 2;

    private static readonly string[] ClipboardExports =
    [
        "acacia_test_world_install",
        "acacia_test_world_uninstall",
        "acacia_test_window_backend_install",
        "acacia_test_window_backend_serve_clipboard",
        "acacia_window_read_clipboard_text_async_by_id",
        "acacia_window_write_clipboard_text_async_by_id",
        "acacia_window_clipboard_async_is_complete",
        "acacia_window_clipboard_async_take",
        "acacia_window_clipboard_async_dispose",
        "acacia_error_get_last",
        "acacia_error_clear",
    ];

    public WindowClipboardNativeTests()
    {
        ContinuationScheduler.Clear();
    }

    public void Dispose()
    {
        ContinuationScheduler.Clear();
    }

    [Fact]
    public void TextWrittenToTheClipboardIsReadBack()
    {
        if (!NativeFfiFixture.IsAvailable("window.clipboard.round-trip", ClipboardExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;

            var empty = main.ReadClipboardTextAsync().GetAwaiter();
            Assert.False(empty.IsCompleted);
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Serve));
            Assert.True(empty.IsCompleted);
            Assert.Equal(string.Empty, empty.GetResult());

            const string text = "caf\u00e9 \u2615 copied";
            var write = main.WriteClipboardTextAsync(text).GetAwaiter();
            Assert.False(write.IsCompleted);
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Serve));
            Assert.True(write.IsCompleted);
            write.GetResult();

            var read = main.ReadClipboardTextAsync().GetAwaiter();
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Serve));
            Assert.True(read.IsCompleted);
            Assert.Equal(text, read.GetResult());
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AwaitingCodeResumesInTheFrameTheExchangeEnds()
    {
        if (!NativeFfiFixture.IsAvailable("window.clipboard.await", ClipboardExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            string? pasted = null;
            async void Paste()
            {
                await Window.Window.Main.WriteClipboardTextAsync("copied");
                pasted = await Window.Window.Main.ReadClipboardTextAsync();
            }

            Paste();
            ContinuationScheduler.Tick();
            Assert.Null(pasted);

            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Serve));
            ContinuationScheduler.Tick();
            Assert.Null(pasted);

            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Serve));
            ContinuationScheduler.Tick();
            Assert.Equal("copied", pasted);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AnExchangeThePlatformDoesNotAnswerThrowsFromItsAwait()
    {
        if (!NativeFfiFixture.IsAvailable("window.clipboard.failure", ClipboardExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;

            var refusedRead = main.ReadClipboardTextAsync().GetAwaiter();
            var refusedWrite = main.WriteClipboardTextAsync("cut").GetAwaiter();
            Assert.Equal(2, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Refuse));
            Assert.True(refusedRead.IsCompleted);
            Assert.True(refusedWrite.IsCompleted);
            var unavailable = Assert.Throws<InvalidOperationException>(() => refusedRead.GetResult());
            Assert.Contains("the clipboard is unavailable to the window", unavailable.Message);
            unavailable = Assert.Throws<InvalidOperationException>(refusedWrite.GetResult);
            Assert.Contains("the clipboard is unavailable to the window", unavailable.Message);

            var unfocused = main.ReadClipboardTextAsync().GetAwaiter();
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(LoseFocus));
            Assert.True(unfocused.IsCompleted);
            var focusLost = Assert.Throws<InvalidOperationException>(() => unfocused.GetResult());
            Assert.Contains("the window lost focus before the clipboard answered", focusLost.Message);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AWorldNoWindowBackendServesRefusesAnExchangeAtOnce()
    {
        if (!NativeFfiFixture.IsAvailable("window.clipboard.no-backend", ClipboardExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var main = Window.Window.Main;

            var read = Assert.Throws<InvalidOperationException>(() => main.ReadClipboardTextAsync());
            Assert.Contains("the world has no Windows", read.Message);
            var write = Assert.Throws<InvalidOperationException>(() => main.WriteClipboardTextAsync("cut"));
            Assert.Contains("the world has no Windows", write.Message);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AWriteRefusesNoTextAndACancelledTokenBeforeItAsksThePlatform()
    {
        var main = Window.Window.Main;
        using var cancelled = new CancellationTokenSource();
        cancelled.Cancel();

        Assert.Throws<ArgumentNullException>(() => main.WriteClipboardTextAsync(null!));
        Assert.Throws<OperationCanceledException>(() => main.WriteClipboardTextAsync("cut", cancelled.Token));
        Assert.Throws<OperationCanceledException>(() => main.ReadClipboardTextAsync(cancelled.Token));
    }
}
