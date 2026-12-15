using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? startupError;

    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupError))]
    public static unsafe int ReadStartupError(byte* output, int capacity)
    {
        var bytes = startupError;
        if (bytes is null)
            return 0;
        if (output is null && capacity == 0)
            return bytes.Length;
        if (output is null || capacity < bytes.Length)
            return -1;
        bytes.CopyTo(new Span<byte>(output, capacity));
        startupError = null;
        return bytes.Length;
    }

    [ThreadStatic]
    private static unsafe delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> startupHostCallback;

    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupHost))]
    public static unsafe void BindStartupHost(delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> callback) =>
        startupHostCallback = callback;

    private static unsafe delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> StartupHostCallback() =>
        startupHostCallback;

    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupReports))]
    public static unsafe void BindStartupReports(delegate* unmanaged[Cdecl]<int, byte*, int, void> callback) =>
        EditorReports.Bind(callback);

    [UnmanagedCallersOnly(EntryPoint = nameof(BindPluginErrors))]
    public static unsafe void BindPluginErrors(delegate* unmanaged[Cdecl]<byte*> lastError) =>
        PluginError.BindHost(lastError);

    [UnmanagedCallersOnly(EntryPoint = nameof(BindPluginSignatureCheck))]
    public static unsafe void BindPluginSignatureCheck(
        delegate* unmanaged[Cdecl]<byte*, nuint, byte*, nuint, byte*, nuint, int> check
    ) => NativePluginSignatures.BindHost(check);

    [ThreadStatic]
    private static byte[]? windowSnapshot;

    [ThreadStatic]
    private static byte[]? overlaySnapshot;

    [ThreadStatic]
    private static byte[]? settingsPageSnapshot;

    [UnmanagedCallersOnly(EntryPoint = nameof(RetireStartupWindow))]
    public static unsafe int RetireStartupWindow(byte* input, int length) =>
        InvokeStartupString(input, length, id => startupSession!.Windows.Retire(id));

    [UnmanagedCallersOnly(EntryPoint = nameof(CompleteStartupWindowClose))]
    public static unsafe int CompleteStartupWindowClose(byte* input, int length) =>
        InvokeStartupString(input, length, json =>
        {
            using var request = JsonDocument.Parse(json);
            var root = request.RootElement;
            startupSession!.Windows.CompleteClose(
                root.GetProperty("id").GetString()!,
                root.GetProperty("instance").GetUInt64(),
                root.GetProperty("request").GetUInt64(),
                root.GetProperty("decision").GetString()!
            );
        });

    [UnmanagedCallersOnly(EntryPoint = nameof(UpdateStartupWindows))]
    public static unsafe int UpdateStartupWindows(byte* input, int length)
    {
        var updated = false;
        var result = WithStartupSession(input, length, (session, json) =>
            session.Invoke(() =>
                updated = session.Windows.UpdateWindows(JsonSerializer.Deserialize<double>(json, JsonOptions))
            )
        );
        return result == 0 && updated ? 1 : result;
    }

    [UnmanagedCallersOnly(EntryPoint = nameof(SetStartupWindowVisibility))]
    public static unsafe int SetStartupWindowVisibility(byte* input, int length) =>
        InvokeStartupString(input, length, json =>
            startupSession!.Windows.SetVisibility(
                JsonSerializer.Deserialize<string[]>(json, JsonOptions)
                    ?? throw new ArgumentException("Window visibility must be an array.")
            )
        );

    [UnmanagedCallersOnly(EntryPoint = nameof(FocusStartupWindow))]
    public static unsafe int FocusStartupWindow(byte* input, int length) => InvokeStartupString(input, length, json =>
        {
            using var request = JsonDocument.Parse(json);
            startupSession!.Windows.SetFocus(
                request.RootElement.GetProperty("previous").GetString(),
                request.RootElement.GetProperty("current").GetString()
            );
        });

    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupWindows))]
    public static unsafe int ReadStartupWindows(byte* output, int capacity) =>
        ReadStartupSnapshot(
            output,
            capacity,
            ref windowSnapshot,
            session => JsonSerializer.SerializeToUtf8Bytes(session.Windows.Snapshot(), JsonOptions),
            "window"
        );

    /// <summary>
    /// Read the live overlays of every open viewport as camelCase JSON
    /// <c>[{viewport, id, visible}]</c>: first with a null buffer for the size,
    /// then with a buffer that size.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupOverlays))]
    public static unsafe int ReadStartupOverlays(byte* output, int capacity) =>
        ReadStartupSnapshot(
            output,
            capacity,
            ref overlaySnapshot,
            session => JsonSerializer.SerializeToUtf8Bytes(session.Overlays.Snapshot(), JsonOptions),
            "overlay"
        );

    /// <summary>
    /// Read the settings page Project Settings shows as camelCase JSON
    /// <c>{path, document, repaints, instance}</c>, or <c>null</c> when none
    /// is shown, in the same two calls as <see cref="ReadStartupOverlays"/>.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupSettingsPage))]
    public static unsafe int ReadStartupSettingsPage(byte* output, int capacity) =>
        ReadStartupSnapshot(
            output,
            capacity,
            ref settingsPageSnapshot,
            session => JsonSerializer.SerializeToUtf8Bytes(session.SettingsPages.Snapshot(), JsonOptions),
            "settings page"
        );

    private static unsafe int ReadStartupSnapshot(
        byte* output,
        int capacity,
        ref byte[]? snapshot,
        Func<EditorPluginStartupSession, byte[]> take,
        string what
    )
    {
        try
        {
            if (output is null && capacity == 0)
            {
                startupError = null;
                byte[]? taken = null;
                lock (StartupGate)
                {
                    var session = startupSession
                        ?? throw new InvalidOperationException("No managed editor startup session is loaded.");
                    session.Invoke(() => taken = take(session));
                }
                snapshot = taken!;
                return taken!.Length;
            }

            if (output is null || snapshot is null || capacity < snapshot.Length)
                return -1;
            var bytes = snapshot;
            snapshot = null;
            bytes.CopyTo(new Span<byte>(output, capacity));
            return bytes.Length;
        }
        catch (Exception error)
        {
            snapshot = null;
            startupError = System.Text.Encoding.UTF8.GetBytes(error.ToString());
            Console.Error.WriteLine($"Acacia editor {what} snapshot failed: " + error);
            return -2;
        }
    }

    [ThreadStatic]
    private static byte[]? gizmoResult;

    /// <summary>
    /// Called with a gizmo batch and no output, runs it with the loaded
    /// session's drawers and returns the result's size; called with no batch
    /// and a buffer, copies the result. -2 on managed failure, with the error kept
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
            return -2;
        }
    }
}
