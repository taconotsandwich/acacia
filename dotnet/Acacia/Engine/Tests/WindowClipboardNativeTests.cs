using Acacia.Engine.Window;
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
            const string text = "caf\u00e9 \u2615 copied";
            string? empty = null;
            string? read = null;

            Task readingEmpty = Run(async () => empty = await main.ReadClipboardTextAsync(TestToken));
            Assert.False(readingEmpty.IsCompleted);
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Serve));
            ContinuationScheduler.Tick();
            Assert.True(readingEmpty.IsCompletedSuccessfully);
            Assert.Equal(string.Empty, empty);

            Task writing = Run(async () => await main.WriteClipboardTextAsync(text, TestToken));
            Assert.False(writing.IsCompleted);
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Serve));
            ContinuationScheduler.Tick();
            Assert.True(writing.IsCompletedSuccessfully);

            Task reading = Run(async () => read = await main.ReadClipboardTextAsync(TestToken));
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Serve));
            ContinuationScheduler.Tick();
            Assert.True(reading.IsCompletedSuccessfully);
            Assert.Equal(text, read);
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
                await Window.Window.Main.WriteClipboardTextAsync("copied", TestToken);
                pasted = await Window.Window.Main.ReadClipboardTextAsync(TestToken);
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

            var refusedRead = main.ReadClipboardTextAsync(TestToken).GetAwaiter();
            var refusedWrite = main.WriteClipboardTextAsync("cut", TestToken).GetAwaiter();
            Assert.Equal(2, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(Refuse));
            Assert.False(refusedRead.IsCompleted);
            ContinuationScheduler.Tick();
            Assert.True(refusedRead.IsCompleted);
            Assert.True(refusedWrite.IsCompleted);
            var unavailable = Assert.Throws<WindowException>(() => refusedRead.GetResult());
            Assert.Contains("the clipboard is unavailable to the window", unavailable.Message);
            Assert.Equal(WindowError.ClipboardUnavailable, unavailable.Error);
            unavailable = Assert.Throws<WindowException>(refusedWrite.GetResult);
            Assert.Contains("the clipboard is unavailable to the window", unavailable.Message);
            Assert.Equal(WindowError.ClipboardUnavailable, unavailable.Error);

            var unfocused = main.ReadClipboardTextAsync(TestToken).GetAwaiter();
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_clipboard(LoseFocus));
            ContinuationScheduler.Tick();
            Assert.True(unfocused.IsCompleted);
            var focusLost = Assert.Throws<WindowException>(() => unfocused.GetResult());
            Assert.Contains("the window lost focus before the clipboard answered", focusLost.Message);
            Assert.Equal(WindowError.ClipboardFocusLost, focusLost.Error);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AWindowTheWorldDoesNotHaveRefusesAnExchangeAtOnce()
    {
        if (!NativeFfiFixture.IsAvailable("window.clipboard.unknown", [.. ClipboardExports, "acacia_window_create"]))
            return;

        ulong first = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, first);
        Window.Window tools;
        try
        {
            tools = Window.Window.Create(new Window.WindowDescriptor { Title = "Tools" });
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(first));
        }

        ulong next = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, next);
        try
        {
            var read = Assert.Throws<WindowException>(() => tools.ReadClipboardTextAsync(TestToken));
            Assert.Contains("window id not found", read.Message);
            Assert.Equal(WindowError.UnknownWindow, read.Error);
            var write = Assert.Throws<WindowException>(() => tools.WriteClipboardTextAsync("cut", TestToken));
            Assert.Contains("window id not found", write.Message);
            Assert.Equal(WindowError.UnknownWindow, write.Error);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(next));
        }
    }

    [Fact]
    public void AWriteRefusesNoTextAndACancelledTokenBeforeItAsksThePlatform()
    {
        var main = Window.Window.Main;
        using var cancelled = new CancellationTokenSource();
        cancelled.Cancel();

        Assert.Throws<ArgumentNullException>(() => main.WriteClipboardTextAsync(null!, TestToken));
        Assert.Throws<OperationCanceledException>(() => main.WriteClipboardTextAsync("cut", cancelled.Token));
        Assert.Throws<OperationCanceledException>(() => main.ReadClipboardTextAsync(cancelled.Token));
    }

    private static CancellationToken TestToken => TestContext.Current.CancellationToken;

    private static Task Run(Func<Task> body) => body();
}
