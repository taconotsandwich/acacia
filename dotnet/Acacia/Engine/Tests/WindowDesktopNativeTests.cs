#nullable enable
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Text;
using Acacia.Engine.Rendering;
using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ContinuationScheduler")]
public sealed class WindowDesktopNativeTests : IDisposable
{
    private const byte DialogDismiss = 0;
    private const byte DialogSelectPaths = 1;
    private const byte DialogUnavailable = 2;
    private const byte DialogCloseWindow = 3;
    private const byte DialogInvalidUtf8 = 4;

    private static readonly string[] DesktopExports =
    [
        "acacia_test_world_install",
        "acacia_test_world_uninstall",
        "acacia_test_window_backend_install",
        "acacia_test_window_backend_enable_file_dialogs",
        "acacia_test_window_backend_answer_file_dialog",
        "acacia_test_window_backend_serve_keep_screen_awake",
        "acacia_test_window_backend_disable_icon_resolver",
        "acacia_window_create",
        "acacia_window_open_file_dialog_async_by_id",
        "acacia_window_save_file_dialog_async_by_id",
        "acacia_window_file_dialog_async_is_complete",
        "acacia_window_file_dialog_async_take",
        "acacia_window_file_dialog_async_dispose",
        "acacia_window_get_keep_screen_awake_by_id",
        "acacia_window_set_keep_screen_awake_by_id",
        "acacia_window_set_icon_by_id",
        "acacia_error_get_last",
        "acacia_error_clear",
    ];

    public WindowDesktopNativeTests()
    {
        ContinuationScheduler.Clear();
    }

    public void Dispose()
    {
        ContinuationScheduler.Clear();
    }

    [Fact]
    public void OpenAndSaveFileDialogsRoundTripUtf8PathsAndDismissal()
    {
        if (!NativeFfiFixture.IsAvailable("window.desktop.file-dialog.round-trip", DesktopExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_enable_file_dialogs(1));
            var main = Window.Window.Main;

            IReadOnlyList<string>? opened = null;
            var options = new FileDialogOptions
            {
                Title = "Open Sprites",
                Directory = "/assets",
                DefaultName = "hero.png",
                AllowMultiple = true,
                Filters = [new FileDialogFilter("Images", ["png", "jpg"]), new FileDialogFilter("All", ["*"])],
            };
            Task openTask = Run(async () => opened = await main.OpenFileDialogAsync(options, TestToken));
            Assert.False(openTask.IsCompleted);
            Assert.Equal(1, AnswerPaths(main.Id.Value, ["/assets/caf\u00e9 1.png", "/assets/hero.jpg"]));
            ContinuationScheduler.Tick();
            Assert.True(openTask.IsCompletedSuccessfully);
            Assert.Equal(["/assets/caf\u00e9 1.png", "/assets/hero.jpg"], opened);

            IReadOnlyList<string>? dismissedOpen = ["sentinel"];
            Task dismissOpen = Run(async () => dismissedOpen = await main.OpenFileDialogAsync(null, TestToken));
            Assert.Equal(
                1,
                NativeTestFixtures.acacia_test_window_backend_answer_file_dialog(
                    main.Id.Value,
                    DialogDismiss,
                    IntPtr.Zero,
                    0
                )
            );
            ContinuationScheduler.Tick();
            Assert.True(dismissOpen.IsCompletedSuccessfully);
            Assert.Null(dismissedOpen);

            string? saved = null;
            Task saveTask = Run(async () =>
                saved = await main.SaveFileDialogAsync(new FileDialogOptions { DefaultName = "slot1.sav" }, TestToken)
            );
            Assert.Equal(1, AnswerPaths(main.Id.Value, ["/saves/slot1.sav"]));
            ContinuationScheduler.Tick();
            Assert.True(saveTask.IsCompletedSuccessfully);
            Assert.Equal("/saves/slot1.sav", saved);

            string? dismissedSave = "sentinel";
            Task dismissSave = Run(async () => dismissedSave = await main.SaveFileDialogAsync(null, TestToken));
            Assert.Equal(
                1,
                NativeTestFixtures.acacia_test_window_backend_answer_file_dialog(
                    main.Id.Value,
                    DialogDismiss,
                    IntPtr.Zero,
                    0
                )
            );
            ContinuationScheduler.Tick();
            Assert.True(dismissSave.IsCompletedSuccessfully);
            Assert.Null(dismissedSave);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void FileDialogRefusesBadFiltersBusyWindowsAndUnavailableHosts()
    {
        if (!NativeFfiFixture.IsAvailable("window.desktop.file-dialog.refusals", DesktopExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;

            // Unavailable host throws PlatformNotSupportedException.
            Assert.Throws<PlatformNotSupportedException>(() => main.OpenFileDialogAsync(null, TestToken));
            Assert.Throws<PlatformNotSupportedException>(() => main.SaveFileDialogAsync(null, TestToken));

            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_enable_file_dialogs(1));

            // Filter refusals: leading dot, wildcard with dot, empty name, empty extensions.
            FileDialogFilter[] badFilters =
            [
                new("Dot", [".png"]),
                new("StarDot", ["*.png"]),
                new("", ["png"]),
                new("Empty", []),
                new("Spaces", ["png "]),
            ];
            foreach (FileDialogFilter bad in badFilters)
            {
                Assert.Throws<InvalidOperationException>(() =>
                    main.OpenFileDialogAsync(new FileDialogOptions { Filters = [bad] }, TestToken)
                );
            }

            // Busy covers both open and save on the same window.
            IReadOnlyList<string>? dismissed = ["sentinel"];
            Task first = Run(async () => dismissed = await main.OpenFileDialogAsync(null, TestToken));
            Assert.Throws<InvalidOperationException>(() => main.OpenFileDialogAsync(null, TestToken));
            Assert.Throws<InvalidOperationException>(() => main.SaveFileDialogAsync(null, TestToken));
            Assert.Equal(
                1,
                NativeTestFixtures.acacia_test_window_backend_answer_file_dialog(
                    main.Id.Value,
                    DialogDismiss,
                    IntPtr.Zero,
                    0
                )
            );
            ContinuationScheduler.Tick();
            Assert.True(first.IsCompletedSuccessfully);
            Assert.Null(dismissed);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void FileDialogErrorsWhenWindowClosesOrPathIsNotValidUnicode()
    {
        if (!NativeFfiFixture.IsAvailable("window.desktop.file-dialog.errors", DesktopExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_enable_file_dialogs(1));

            var secondary = Window.Window.Create(new WindowDescriptor { Title = "Secondary" });
            var closingAwaiter = secondary.OpenFileDialogAsync(null, TestToken).GetAwaiter();
            Assert.Equal(
                1,
                NativeTestFixtures.acacia_test_window_backend_answer_file_dialog(
                    secondary.Id.Value,
                    DialogCloseWindow,
                    IntPtr.Zero,
                    0
                )
            );
            ContinuationScheduler.Tick();
            Assert.True(closingAwaiter.IsCompleted);
            var closedErr = Assert.Throws<InvalidOperationException>(() => closingAwaiter.GetResult());
            Assert.Contains("window id not found", closedErr.Message);

            var main = Window.Window.Main;
            var utf8Awaiter = main.OpenFileDialogAsync(new FileDialogOptions { AllowMultiple = true }, TestToken)
                .GetAwaiter();
            Assert.Equal(
                1,
                NativeTestFixtures.acacia_test_window_backend_answer_file_dialog(
                    main.Id.Value,
                    DialogInvalidUtf8,
                    IntPtr.Zero,
                    0
                )
            );
            ContinuationScheduler.Tick();
            Assert.True(utf8Awaiter.IsCompleted);
            var utf8Err = Assert.Throws<InvalidOperationException>(() => utf8Awaiter.GetResult());
            Assert.Contains("UTF-8", utf8Err.Message);

            var unavailAwaiter = main.SaveFileDialogAsync(null, TestToken).GetAwaiter();
            Assert.Equal(
                1,
                NativeTestFixtures.acacia_test_window_backend_answer_file_dialog(
                    main.Id.Value,
                    DialogUnavailable,
                    IntPtr.Zero,
                    0
                )
            );
            ContinuationScheduler.Tick();
            Assert.True(unavailAwaiter.IsCompleted);
            Assert.Throws<PlatformNotSupportedException>(() => unavailAwaiter.GetResult());
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void CancelledAndAbandonedFileDialogHandlesFinalizeSafelyWithoutBoundWorld()
    {
        if (!NativeFfiFixture.IsAvailable("window.desktop.file-dialog.finalizer", DesktopExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        WeakReference abandoned;
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_enable_file_dialogs(1));
            abandoned = StartAndCancelFileDialog();
            ContinuationScheduler.Tick();
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }

        // Force finalization AFTER the test world is uninstalled (no world bound on finalizer thread).
        for (int attempt = 0; attempt < 20 && abandoned.IsAlive; attempt++)
        {
            GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: true, compacting: true);
            GC.WaitForPendingFinalizers();
        }
        Assert.False(
            abandoned.IsAlive,
            "abandoned file dialog operation should be finalized cleanly after world teardown"
        );
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference StartAndCancelFileDialog()
    {
        using var cts = new CancellationTokenSource();
        var awaitable = Window.Window.Main.OpenFileDialogAsync(null, cts.Token);
        cts.Cancel();
        return new WeakReference(awaitable);
    }

    [Fact]
    public void KeepScreenAwakeReportsAppliedStateAndNeverThrowsWhenUnsupported()
    {
        if (!NativeFfiFixture.IsAvailable("window.desktop.keep-screen-awake", DesktopExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;
            Assert.False(main.KeepScreenAwake);

            // Supported backend applies true and then false.
            main.KeepScreenAwake = true;
            Assert.False(main.KeepScreenAwake);
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_keep_screen_awake(1));
            Assert.True(main.KeepScreenAwake);

            main.KeepScreenAwake = false;
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_keep_screen_awake(1));
            Assert.False(main.KeepScreenAwake);

            // Unsupported backend (e.g. Linux/web) never throws and reports false.
            main.KeepScreenAwake = true;
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_keep_screen_awake(0));
            Assert.False(main.KeepScreenAwake);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void SetIconAcceptsRuntimeAndEmptyTexturesAndRefusesRenderOrMissingRendering()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "window.desktop.set-icon",
                [
                    .. DesktopExports,
                    "acacia_runtime_texture_create",
                    "acacia_runtime_texture_destroy",
                    "acacia_render_texture_create",
                    "acacia_render_texture_destroy",
                ]
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;

            using var runtimeTex = new RuntimeTexture(4, 4, TextureFormat.Rgba8UnormSrgb);
            using var renderTex = new RenderTexture(4, 4, TextureFormat.Rgba8UnormSrgb);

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

    private static unsafe int AnswerPaths(ulong windowId, string[] paths)
    {
        using var ms = new MemoryStream();
        Span<byte> lenBytes = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(lenBytes, (uint)paths.Length);
        ms.Write(lenBytes);
        foreach (string path in paths)
        {
            byte[] utf8 = Encoding.UTF8.GetBytes(path);
            BinaryPrimitives.WriteUInt32LittleEndian(lenBytes, (uint)utf8.Length);
            ms.Write(lenBytes);
            ms.Write(utf8);
        }
        byte[] payload = ms.ToArray();
        fixed (byte* ptr = payload)
        {
            return NativeTestFixtures.acacia_test_window_backend_answer_file_dialog(
                windowId,
                DialogSelectPaths,
                (IntPtr)ptr,
                payload.Length
            );
        }
    }

    private static CancellationToken TestToken => TestContext.Current.CancellationToken;

    private static Task Run(Func<Task> body) => body();
}
