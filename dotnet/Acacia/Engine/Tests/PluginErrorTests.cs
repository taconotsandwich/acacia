// End-to-end test for reading a native plugin's thread-local error message.
//
// Proves that after a Rust plugin's `extern "C"` fn fails and records a
// message via `acacia_dylib::set_last_error`, the C# side can read it back
// through `PluginError.GetLastError`. The fixture is the `error-plugin`
// cdylib under crates/acacia-dylib/tests/fixtures/error-plugin (manifest
// name `error_plugin`), whose `trigger_error() -> i32` sets
// "error-plugin failure: boom" and returns -1.
//
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class PluginErrorTests
{
    private const string PluginName = "error_plugin";

    // The import lives in this test assembly, NOT in Acacia.Engine.
    // `NativeLibrary.SetDllImportResolver` is per-assembly, so the engine's
    // own resolver does not cover this declaration -- the test must call
    // `EnsureInstalledFor(thisAssembly)` for it to resolve.
    [LibraryImport(PluginName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int trigger_error();

    [Fact]
    public void GetLastError_AfterFailedPluginCall_ReturnsPluginMessage()
    {
        if (!NativePluginFixture.TryPrepare(
            "native-plugin.error",
            "error-plugin",
            PluginName,
            out string dylibPath))
        {
            return;
        }

        NativeLibraryResolver.RegisterPluginLibrary(
            PluginName,
            Path.Combine(
                Path.GetDirectoryName(dylibPath)!,
                "missing-plugin.dylib"));
        Assert.Null(PluginError.GetLastError(PluginName));

        NativeLibraryResolver.RegisterPluginLibrary(PluginName, dylibPath);
        NativeLibraryResolver.EnsureInstalledFor(typeof(PluginErrorTests).Assembly);

        // The plugin's error message is thread-local: `trigger_error` and the
        // subsequent `GetLastError` MUST run on the same thread, so both stay
        // inline in this synchronous test body.
        Assert.Equal(-1, trigger_error());
        Assert.Equal("error-plugin failure: boom", PluginError.GetLastError(PluginName));
    }

    [Fact]
    public void GetLastError_StaticMainRegistrationWithoutRecordedError_ReturnsNull()
    {
        const string StaticPluginName = "static_plugin_without_error_export";

        NativeLibraryResolver.RegisterPluginLibrary(StaticPluginName, "@main");
        try
        {
            // The message is thread-local, and on macOS the main program's
            // lookup also sees exports of plugins other tests loaded globally,
            // so read on a fresh thread that has recorded nothing.
            string? message = "unread";
            var reader = new Thread(() => message = PluginError.GetLastError(StaticPluginName));
            reader.Start();
            reader.Join();
            Assert.Null(message);
        }
        finally
        {
            NativeLibraryResolver.UnregisterPluginLibrary(StaticPluginName);
        }
    }

}
