// `PluginError` reads the message the engine keeps for each thread, so reading a
// real plugin's message takes an engine that loaded that plugin. That end-to-end
// path is tested from Rust, in acacia-runtime's managed plugin import tests. This
// test covers what a thread with nothing recorded sees.
using Xunit;

namespace Acacia.Engine.Tests;

public class PluginErrorTests
{
    [Fact]
    public void ReadLastError_ThreadWithNothingRecorded_ReturnsNull()
    {
        // The message is thread-local, and on macOS the main program's lookup
        // also sees exports of plugins other tests loaded globally, so read on a
        // fresh thread that has recorded nothing.
        string? message = "unread";
        var reader = new Thread(() => message = PluginError.ReadLastError());
        reader.Start();
        reader.Join();
        Assert.Null(message);
    }
}
