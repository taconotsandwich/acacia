// `PluginError` reads the message the engine keeps for each thread, so reading a
// real plugin's message takes an engine that loaded that plugin. That end-to-end
// path is tested from Rust, in acacia-runtime's managed plugin import tests. These
// tests cover what a process without a plugin host sees.
using Xunit;

namespace Acacia.Engine.Tests;

public class PluginErrorTests
{
    [Fact]
    public void GetLastError_UnregisteredPlugin_ReturnsNull()
    {
        Assert.Null(PluginError.GetLastError("plugin_that_was_never_registered"));
    }

    [Fact]
    public void GetLastError_HostWithoutPluginExport_ReturnsNull()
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
