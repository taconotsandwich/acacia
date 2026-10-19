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

    [ThreadStatic]
    private static byte[]? gizmoResult;

    /// <summary>
    /// Called with a gizmo batch and no output, runs it with the loaded
    /// session's drawers and returns the result's size; called with no batch
    /// and a buffer, copies the result. -1 on failure, with the error kept
    /// for <see cref="ReadStartupError"/>.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(DrawStartupGizmos))]
    public static unsafe int DrawStartupGizmos(byte* request, int length, byte* output, int capacity)
    {
        try
        {
            if (request is not null)
            {
                startupError = null;
                gizmoResult = null;
                var batch = new ReadOnlySpan<byte>(request, length).ToArray();
                lock (StartupGate)
                {
                    if (startupSession is null)
                        throw new InvalidOperationException("No managed editor startup session is loaded.");
                    gizmoResult = startupSession.DrawGizmos(batch);
                }
                return gizmoResult.Length;
            }

            if (output is null || gizmoResult is null || capacity < gizmoResult.Length)
                return -1;
            var bytes = gizmoResult;
            gizmoResult = null;
            bytes.CopyTo(new Span<byte>(output, capacity));
            return bytes.Length;
        }
        catch (Exception error)
        {
            gizmoResult = null;
            startupError = System.Text.Encoding.UTF8.GetBytes(error.ToString());
            return -1;
        }
    }
}
