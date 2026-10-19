using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor.Windows;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? startupError;

    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupError))]
    public static unsafe int ReadStartupError(byte* output, int capacity)
    {
        var bytes = startupError;
        if (bytes is null) return 0;
        if (output is null && capacity == 0) return bytes.Length;
        if (output is null || capacity < bytes.Length) return -1;
        bytes.CopyTo(new Span<byte>(output, capacity));
        startupError = null;
        return bytes.Length;
    }

    [ThreadStatic]
    private static nint startupHostCallback;

    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupHost))]
    public static void BindStartupHost(nint callback) => startupHostCallback = callback;

    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupReports))]
    public static void BindStartupReports(nint callback) => EditorReports.Bind(callback);

    [ThreadStatic]
    private static byte[]? windowSnapshot;

    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupWindows))]
    public static unsafe int ReadStartupWindows(byte* output, int capacity)
    {
        try
        {
            if (output is null && capacity == 0)
            {
                startupError = null;
                lock (StartupGate)
                {
                    if (startupSession is null)
                        throw new InvalidOperationException("No managed editor startup session is loaded.");
                    startupSession.Invoke(() => windowSnapshot = JsonSerializer.SerializeToUtf8Bytes(EditorWindowRegistry.GetOpenWindows()));
                }
                return windowSnapshot!.Length;
            }

            if (output is null || windowSnapshot is null || capacity < windowSnapshot.Length)
                return -1;
            var bytes = windowSnapshot;
            windowSnapshot = null;
            bytes.CopyTo(new Span<byte>(output, capacity));
            return bytes.Length;
        }
        catch (Exception error)
        {
            windowSnapshot = null;
            startupError = System.Text.Encoding.UTF8.GetBytes(error.ToString());
            Console.Error.WriteLine("Acacia editor window snapshot failed: " + error);
            return -1;
        }
    }
}
