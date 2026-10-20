using System.Text;
using Xunit;

namespace Acacia.Editor.Tests;

[CollectionDefinition("Startup snapshot exports", DisableParallelization = true)]
public sealed class StartupSnapshotExportsCollection
{
}

[Collection("Startup snapshot exports")]
public sealed class EditorStartupSnapshotTests
{
    [Fact]
    public unsafe void StartupSnapshots_ReportManagedFailuresWithTheBootstrapErrorCode()
    {
        delegate* unmanaged<void> shutdown = &EditorPluginBootstrap.ShutdownStartupSession;
        shutdown();
        try
        {
            CheckSnapshot(&EditorPluginBootstrap.ReadStartupWindows);
            CheckSnapshot(&EditorPluginBootstrap.ReadStartupOverlays);
            CheckSnapshot(&EditorPluginBootstrap.ReadStartupSettingsPage);
            delegate* unmanaged<byte*, int, byte*, int, int> draw = &EditorPluginBootstrap.DrawStartupGizmos;
            byte[] request = Encoding.UTF8.GetBytes("{}");
            fixed (byte* input = request)
            {
                Assert.Equal(-2, draw(input, request.Length, null, 0));
            }
            CheckRecordedError();
        }
        finally
        {
            shutdown();
        }
    }

    private static unsafe void CheckSnapshot(delegate* unmanaged<byte*, int, int> read)
    {
        Assert.Equal(-2, read(null, 0));
        CheckRecordedError();
        Assert.Equal(-1, read(null, 1));
        delegate* unmanaged<byte*, int, int> error = &EditorPluginBootstrap.ReadStartupError;
        Assert.Equal(0, error(null, 0));
    }

    private static unsafe void CheckRecordedError()
    {
        delegate* unmanaged<byte*, int, int> read = &EditorPluginBootstrap.ReadStartupError;
        int length = read(null, 0);
        Assert.True(length > 0);
        byte[] bytes = new byte[length];
        fixed (byte* output = bytes)
        {
            Assert.Equal(length, read(output, bytes.Length));
        }
        Assert.Contains("No managed editor startup session is loaded", Encoding.UTF8.GetString(bytes));
        Assert.Equal(0, read(null, 0));
    }
}
