using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.CompilerServices;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor;

/// <summary>
/// CoreCLR entry point used by the native editor shell to load managed editor declarations at startup.
/// </summary>
internal static partial class EditorPluginBootstrap
{
    private static readonly object StartupGate = new();
    internal static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        Converters = { new Aabb3DJsonConverter() },
    };

    private sealed class Aabb3DJsonConverter : JsonConverter<Aabb3D>
    {
        public override Aabb3D Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType != JsonTokenType.StartObject)
                throw new JsonException("Expected object for Aabb3D.");

            Vector3? min = null;
            Vector3? max = null;
            while (reader.Read())
            {
                if (reader.TokenType == JsonTokenType.EndObject)
                    break;
                if (reader.TokenType != JsonTokenType.PropertyName)
                    throw new JsonException("Expected property name for Aabb3D.");

                string? name = reader.GetString();
                reader.Read();
                switch (name)
                {
                    case "min":
                        min = ReadVector3(ref reader);
                        break;
                    case "max":
                        max = ReadVector3(ref reader);
                        break;
                    default:
                        reader.Skip();
                        break;
                }
            }

            if (min is null || max is null)
                throw new JsonException("Aabb3D requires 'min' and 'max'.");
            return Aabb3D.FromMinMax(min.Value, max.Value);
        }

        public override void Write(Utf8JsonWriter writer, Aabb3D value, JsonSerializerOptions options)
        {
            writer.WriteStartObject();
            WriteVector3(writer, "min", value.Min);
            WriteVector3(writer, "max", value.Max);
            writer.WriteEndObject();
        }

        private static Vector3 ReadVector3(ref Utf8JsonReader reader)
        {
            if (reader.TokenType != JsonTokenType.StartArray)
                throw new JsonException("Expected array for Vector3.");
            float[] values = new float[3];
            for (int i = 0; i < 3; i++)
            {
                if (!reader.Read() || reader.TokenType != JsonTokenType.Number)
                    throw new JsonException("Expected three numbers for Vector3.");
                values[i] = reader.GetSingle();
            }
            if (!reader.Read() || reader.TokenType != JsonTokenType.EndArray)
                throw new JsonException("Expected end of Vector3 array.");
            return new Vector3(values[0], values[1], values[2]);
        }

        private static void WriteVector3(Utf8JsonWriter writer, string name, Vector3 value)
        {
            writer.WritePropertyName(name);
            writer.WriteStartArray();
            writer.WriteNumberValue(value.X);
            writer.WriteNumberValue(value.Y);
            writer.WriteNumberValue(value.Z);
            writer.WriteEndArray();
        }
    }

    private static System.Runtime.InteropServices.GCHandle _resultHandle;
    private static System.Runtime.InteropServices.GCHandle _buildFailuresHandle;
    private static System.Runtime.InteropServices.GCHandle _assetFailuresHandle;
    private static System.Runtime.InteropServices.GCHandle _assetPreviewHandle;

    internal sealed record StoppedWindows(
        bool HasStatePersistence,
        string? ProjectIdentity,
        IReadOnlyList<EditorWindowState> Windows
    );

    private static EditorPluginStartupSession? _startupSession;
    private static EditorPluginStartupSession? _pendingSession;
    private static StoppedWindows? _stoppedWindows;
    private static byte[]? _capturedWindowState;
    private static string? _loadedProjectCodeIdentity;
    private static readonly List<string> NativePlugins = new();

    [UnmanagedCallersOnly(EntryPoint = nameof(LoadStartupDeclarations))]
    public static unsafe int LoadStartupDeclarations(
        byte* pluginPathsJsonPtr,
        int pluginPathsJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        if (resultJsonPtr is null || resultJsonLen is null)
        {
            return -1;
        }

        *resultJsonPtr = null;
        *resultJsonLen = 0;
        FreeResultHandle();

        try
        {
            _startupError = null;
            var pluginPaths = DecodePluginPaths(pluginPathsJsonPtr, pluginPathsJsonLen);
            WriteResult(PrepareStartupSession(pluginPaths), resultJsonPtr, resultJsonLen);
            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            _startupError = Encoding.UTF8.GetBytes(message);
            Console.Error.WriteLine("Acacia editor plugin bootstrap failed: " + message);
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = nameof(FreeStartupDeclarations))]
    public static void FreeStartupDeclarations() => FreePendingSession();

    internal static void FreePendingSession()
    {
        lock (StartupGate)
        {
            FreeResultHandle();
            var pending = _pendingSession;
            _pendingSession = null;
            pending?.Dispose();
        }
    }

    /// <summary>
    /// Run the unload side of the running session, for a prepared session to
    /// replace. The host loads and unloads native plugins before it commits,
    /// so no editor code is running while they change.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(StopStartupSession))]
    public static int StopStartupSession() => StopPendingSession();

    internal static int StopPendingSession()
    {
        try
        {
            _startupError = null;
            lock (StartupGate)
            {
                if (_pendingSession is null)
                {
                    return -1;
                }

                FreeResultHandle();
                _capturedWindowState = null;
                var previous = _startupSession;
                if (previous is not null)
                {
                    var keepStopped = !previous.HasProject && _stoppedWindows?.ProjectIdentity is not null;
                    if (!keepStopped)
                    {
                        _stoppedWindows = null;
                    }
                    var unloadReason =
                        previous.HasProject
                        && _pendingSession.HasProject
                        && !previous.SharesProjectIdentity(_pendingSession)
                            ? CodeUnloadReason.Shutdown
                            : CodeUnloadReason.Reload;
                    try
                    {
                        // Stop waits out the grace period for work still ending,
                        // then cuts off and reports what is left.
                        previous.Stop(EditorReports.Warn, unloadReason, captured =>
                        {
                            if (!keepStopped)
                            {
                                _stoppedWindows = previous.CaptureStoppedWindows(captured);
                                _capturedWindowState = JsonSerializer.SerializeToUtf8Bytes(captured, JsonOptions);
                            }
                        });
                    }
                    finally
                    {
                        _startupSession = null;
                        WatchUnload(previous, EditorReports.Warn);
                    }
                }
            }

            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            _startupError = Encoding.UTF8.GetBytes(message);
            Console.Error.WriteLine("Acacia editor plugin stop failed: " + message);
            return -2;
        }
    }

    /// <summary>
    /// Start the prepared session, after <see cref="StopStartupSession"/>: the
    /// load side of the reload. The new code can import the native plugins named in
    /// the JSON object <paramref name="librariesJsonPtr"/> points at, of project keys
    /// and library paths. The result is the new session's full declaration document,
    /// with what its <c>[OnCodeInitializing]</c> hooks registered.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(CommitStartupDeclarations))]
    public static unsafe int CommitStartupDeclarations(
        byte* librariesJsonPtr,
        int librariesJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        if (resultJsonPtr is null || resultJsonLen is null)
        {
            return -1;
        }

        *resultJsonPtr = null;
        *resultJsonLen = 0;
        try
        {
            WriteResult(
                CommitPendingSession(DecodeString(librariesJsonPtr, librariesJsonLen)),
                resultJsonPtr,
                resultJsonLen
            );
            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            _startupError = Encoding.UTF8.GetBytes(message);
            Console.Error.WriteLine("Acacia editor plugin commit failed: " + message);
            return -2;
        }
    }

    internal static EditorStartupDeclarations CommitPendingSession(string librariesJson)
    {
        _startupError = null;
        lock (StartupGate)
        {
            if (_pendingSession is null)
            {
                throw new InvalidOperationException("No pending editor session is prepared.");
            }

            var next = _pendingSession;
            _pendingSession = null;
            var keepStopped = !next.HasProject && _stoppedWindows?.ProjectIdentity is not null;
            var stopped = keepStopped ? null : _stoppedWindows;
            if (!keepStopped)
            {
                _stoppedWindows = null;
            }
            CodeLoadReason loadReason;
            if (next.HasProjectCode)
            {
                loadReason = string.Equals(_loadedProjectCodeIdentity, next.ProjectIdentity, StringComparison.Ordinal)
                    ? CodeLoadReason.Reload
                    : CodeLoadReason.Initial;
            }
            else
            {
                if (
                    next.HasProject
                    && !string.Equals(_loadedProjectCodeIdentity, next.ProjectIdentity, StringComparison.Ordinal)
                )
                {
                    _loadedProjectCodeIdentity = null;
                }
                loadReason = CodeLoadReason.Initial;
            }
            try
            {
                PublishNativePlugins(librariesJson);
                _startupSession = next;
                next.Start(
                    stopped is not null && next.SharesProject(stopped.HasStatePersistence, stopped.ProjectIdentity)
                        ? stopped.Windows
                        : null,
                    loadReason
                );
                if (next.HasProjectCode)
                {
                    _loadedProjectCodeIdentity = next.ProjectIdentity;
                }
            }
            catch
            {
                _startupSession = null;
                if (!keepStopped)
                {
                    // Keep the captured windows so the next reload that works
                    // can restore them even after a built-in fallback session.
                    _stoppedWindows = stopped;
                }
                next.Abort();
                WatchUnload(next, EditorReports.Warn);
                throw;
            }
            return next.Declarations;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = nameof(ExecuteStartupCommand))]
    public static unsafe int ExecuteStartupCommand(byte* commandIdPtr, int commandIdLen) =>
        WithStartupSession(commandIdPtr, commandIdLen, (session, commandId) => session.ExecuteLocalCommand(commandId));

    [UnmanagedCallersOnly(EntryPoint = nameof(RunStartupHooks))]
    public static unsafe int RunStartupHooks(byte* hookPtr, int hookLen) =>
        WithStartupSession(hookPtr, hookLen, (session, hook) =>
            session.RunPlayModeHooks(Enum.Parse<EditorHook>(hook, ignoreCase: true))
        );

    [UnmanagedCallersOnly(EntryPoint = nameof(RaiseStartupEvent))]
    public static unsafe int RaiseStartupEvent(byte* eventJsonPtr, int eventJsonLen) =>
        WithStartupSession(eventJsonPtr, eventJsonLen, (session, eventJson) => session.RaiseEvent(eventJson));

    /// <summary>
    /// Run one stage of the loaded session's build processors and write the
    /// ones that threw as a JSON array. The buffer stays pinned for the
    /// native caller until the next call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(RunStartupBuildProcessors))]
    public static unsafe int RunStartupBuildProcessors(
        byte* stageJsonPtr,
        int stageJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        IReadOnlyList<string> failures = Array.Empty<string>();
        var code = WithStartupSession(stageJsonPtr, stageJsonLen, (session, stageJson) =>
            failures = session.RunBuildProcessors(stageJson)
        );
        if (code == 0)
        {
            PinJson(ref _buildFailuresHandle, failures, resultJsonPtr, resultJsonLen);
        }

        return code;
    }

    /// <summary>
    /// Run the loaded session's asset postprocessors with the changes of one
    /// import and write the ones that threw as a JSON array. The buffer stays
    /// pinned for the native caller until the next call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(RunStartupAssetPostprocessors))]
    public static unsafe int RunStartupAssetPostprocessors(
        byte* changesJsonPtr,
        int changesJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        IReadOnlyList<string> failures = Array.Empty<string>();
        var code = WithStartupSession(changesJsonPtr, changesJsonLen, (session, changesJson) =>
            failures = session.RunAssetPostprocessors(changesJson)
        );
        if (code == 0)
        {
            PinJson(ref _assetFailuresHandle, failures, resultJsonPtr, resultJsonLen);
        }

        return code;
    }

    /// <summary>
    /// Run one asset preview operation on the loaded session and write the
    /// provider's answer as JSON. The buffer stays pinned for the native caller
    /// until the next call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(RunStartupAssetPreview))]
    public static unsafe int RunStartupAssetPreview(
        byte* callJsonPtr,
        int callJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        AssetPreviewReply reply = new();
        var code = WithStartupSession(callJsonPtr, callJsonLen, (session, callJson) =>
            reply = session.CallAssetPreview(callJson)
        );
        if (code == 0)
        {
            PinJson(ref _assetPreviewHandle, reply, resultJsonPtr, resultJsonLen);
        }

        return code;
    }

    // What a tick left behind rides in the low bits of its answer, under how
    // many items ran.
    private const int TickUpdatesSubscribed = 1;
    private const int TickWorkDue = 2;
    private const int TickRanShift = 2;

    /// <summary>
    /// Run the loaded session's due work, once per session tick on the thread
    /// that owns the session: the calls its editor code delayed, its update
    /// handlers and what it awaited and has resumed. Returns how many delayed
    /// calls and posted items ran (update handlers are not counted), shifted
    /// left by two, with bit 0 set while an update handler is added and bit 1
    /// set when more posted work was ready than one tick runs; 0 when no
    /// session is loaded, and a negative code on failure.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(TickStartupSession))]
    public static int TickStartupSession() => TickCurrentSession();

    internal static int TickCurrentSession()
    {
        try
        {
            _startupError = null;
            lock (StartupGate)
            {
                return _startupSession is { } session ? EncodeTick(session.Tick()) : 0;
            }
        }
        catch (Exception error)
        {
            var message = error.ToString();
            _startupError = Encoding.UTF8.GetBytes(message);
            Console.Error.WriteLine("Acacia editor plugin tick failed: " + message);
            return -2;
        }
    }

    private static int EncodeTick(EditorSessionContext.SessionTick tick) =>
        (Math.Min(tick.Ran, int.MaxValue >> TickRanShift) << TickRanShift)
        | (tick.UpdatesSubscribed ? TickUpdatesSubscribed : 0)
        | (tick.WorkDue ? TickWorkDue : 0);

    [UnmanagedCallersOnly(EntryPoint = nameof(ShutdownStartupSession))]
    public static int ShutdownStartupSession() => ShutdownSessions();

    /// <summary>
    /// Read the window states captured when the previous startup session stopped
    /// or shut down, as UTF-8 JSON. Returns 0 when nothing was captured; follows
    /// the two-phase size-query/copy protocol.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ReadCapturedWindowState))]
    public static unsafe int ReadCapturedWindowState(byte* output, int capacity)
    {
        lock (StartupGate)
        {
            var bytes = _capturedWindowState;
            if (bytes is null)
                return 0;
            if (output is null && capacity == 0)
                return bytes.Length;
            if (output is null || capacity < bytes.Length)
                return -1;
            bytes.CopyTo(new Span<byte>(output, capacity));
            _capturedWindowState = null;
            return bytes.Length;
        }
    }

    internal static int ShutdownSessions()
    {
        try
        {
            _startupError = null;
            lock (StartupGate)
            {
                var pending = _pendingSession;
                var running = _startupSession;
                _pendingSession = null;
                _startupSession = null;
                _stoppedWindows = null;
                _capturedWindowState = null;
                _loadedProjectCodeIdentity = null;
                try
                {
                    pending?.Dispose();
                }
                finally
                {
                    if (running is not null)
                    {
                        running.Stop(EditorReports.Warn, CodeUnloadReason.Shutdown, captured =>
                            _capturedWindowState = JsonSerializer.SerializeToUtf8Bytes(captured, JsonOptions)
                        );
                    }
                }
            }
            return 0;
        }
        catch (Exception error)
        {
            _startupError = Encoding.UTF8.GetBytes(error.ToString());
            return -2;
        }
    }

    internal static void PrepareStartupSessionForTesting(EditorPluginPaths paths) => PrepareStartupSession(paths);

    internal static EditorPluginStartupSession? CurrentSessionForTesting()
    {
        lock (StartupGate)
        {
            return _startupSession;
        }
    }

    /// <summary>
    /// The declarations a session reads; <paramref name="enginePackages"/> are
    /// the engine packages the project enables, none when omitted.
    /// </summary>
    internal static EditorStartupDeclarations LoadStartupDeclarationsForTesting(
        IReadOnlyList<string> pluginPaths,
        string? projectPath = null,
        IReadOnlyList<string>? enginePackages = null
    )
    {
        using var session = CreateStartupSessionForTesting(pluginPaths, projectPath, enginePackages: enginePackages);
        return session.Declarations;
    }

    /// <summary>
    /// A started session without the native host. Its work gets
    /// <paramref name="cancelGrace"/>, none when omitted, to end once its code
    /// begins to unload.
    /// </summary>
    internal static EditorPluginStartupSession CreateStartupSessionForTesting(
        IReadOnlyList<string> pluginPaths,
        string? projectPath = null,
        string? projectIdentity = null,
        IReadOnlyList<EditorWindowState>? savedWindows = null,
        IReadOnlyList<string>? enginePackages = null,
        TimeSpan cancelGrace = default
    )
    {
        var session = EditorPluginStartupSession.Create(
            new EditorPluginPaths(
                pluginPaths,
                projectPath,
                enginePackages ?? Array.Empty<string>(),
                (int)cancelGrace.TotalMilliseconds,
                projectIdentity,
                savedWindows
            )
        );
        session.Start(null, CodeLoadReason.Initial);
        return session;
    }

    /// <summary>
    /// Reload <paramref name="current"/> as a commit does, without the native
    /// host, reporting the work its stop cuts off to <paramref name="warn"/>.
    /// </summary>
    internal static EditorPluginStartupSession ReloadForTesting(
        EditorPluginStartupSession current,
        IReadOnlyList<string> pluginPaths,
        string? projectPath = null,
        Action<string>? warn = null,
        string? projectIdentity = null,
        IReadOnlyList<EditorWindowState>? savedWindows = null
    )
    {
        var next = EditorPluginStartupSession.Create(
            new EditorPluginPaths(pluginPaths, projectPath, Array.Empty<string>(), 0, projectIdentity, savedWindows)
        );
        var switchingProjects = current.HasProject && next.HasProject && !current.SharesProjectIdentity(next);
        var unloadReason = switchingProjects ? CodeUnloadReason.Shutdown : CodeUnloadReason.Reload;
        var loadReason =
            switchingProjects || (next.HasProjectCode && !current.HasProjectCode)
                ? CodeLoadReason.Initial
                : CodeLoadReason.Reload;
        var windows = current.Stop(warn ?? EditorReports.Warn, unloadReason);
        next.Start(next.SharesProjectWith(current) ? windows : null, loadReason);
        return next;
    }

    /// <summary>Reload as a commit does, and watch the old code unload as a commit does.</summary>
    internal static EditorPluginStartupSession ReloadForTesting(
        EditorPluginStartupSession current,
        IReadOnlyList<string> pluginPaths,
        Action<string> warn,
        out Task unloadWatch
    )
    {
        var next = ReloadForTesting(current, pluginPaths, warn: warn);
        unloadWatch = WatchUnload(current, warn);
        return next;
    }

    // The reload replaced `previous`; warn if its code stays loaded.
    private static Task WatchUnload(EditorPluginStartupSession? previous, Action<string> warn) =>
        previous?.UnloadedContext is { } unloaded ? EditorCodeUnloadWatch.Watch(unloaded, warn) : Task.CompletedTask;

    private static EditorStartupDeclarations PrepareStartupSession(EditorPluginPaths pluginPaths)
    {
        lock (StartupGate)
        {
            _pendingSession?.Dispose();
            _pendingSession = null;
            _pendingSession = EditorPluginStartupSession.Create(pluginPaths);
            return _pendingSession.Declarations;
        }
    }

    private static unsafe int InvokeStartupString(byte* valuePtr, int valueLen, Action<string> callback) =>
        WithStartupSession(valuePtr, valueLen, (session, value) => session.Invoke(() => callback(value)));

    private static unsafe int WithStartupSession(
        byte* valuePtr,
        int valueLen,
        Action<EditorPluginStartupSession, string> callback
    )
    {
        try
        {
            _startupError = null;
            var value = DecodeString(valuePtr, valueLen);
            lock (StartupGate)
            {
                if (_startupSession is null)
                {
                    throw new InvalidOperationException("No managed editor startup session is loaded.");
                }

                callback(_startupSession, value);
            }

            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            _startupError = Encoding.UTF8.GetBytes(message);
            Console.Error.WriteLine("Acacia editor plugin invocation failed: " + message);
            return -2;
        }
    }

    private static unsafe EditorPluginPaths DecodePluginPaths(byte* pluginPathsJsonPtr, int pluginPathsJsonLen)
    {
        if (pluginPathsJsonPtr is null || pluginPathsJsonLen <= 0)
        {
            return EditorPluginPaths.None;
        }

        var json = DecodeString(pluginPathsJsonPtr, pluginPathsJsonLen);
        return JsonSerializer.Deserialize<EditorPluginPaths>(json, JsonOptions) ?? EditorPluginPaths.None;
    }

    private static void PublishNativePlugins(string librariesJson)
    {
        foreach (var name in NativePlugins)
        {
            NativeLibraryResolver.UnregisterPluginLibrary(name);
        }

        NativePlugins.Clear();
        var libraries = JsonSerializer.Deserialize<Dictionary<string, string>>(librariesJson);
        foreach (var (name, path) in libraries ?? new())
        {
            NativeLibraryResolver.RegisterPluginLibrary(name, path);
            NativePlugins.Add(name);
        }
    }

    private static unsafe string DecodeString(byte* valuePtr, int valueLen)
    {
        if (valuePtr is null || valueLen < 0)
        {
            throw new ArgumentException("Managed editor bootstrap received an invalid UTF-8 buffer.");
        }

        return Encoding.UTF8.GetString(valuePtr, valueLen);
    }

    private static void FreeResultHandle()
    {
        if (_resultHandle.IsAllocated)
        {
            _resultHandle.Free();
        }
    }

    // The document stays pinned for the native caller until the next load,
    // commit or free.
    private static unsafe void WriteResult(
        EditorStartupDeclarations declarations,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        var bytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(declarations, JsonOptions));
        _resultHandle = System.Runtime.InteropServices.GCHandle.Alloc(
            bytes,
            System.Runtime.InteropServices.GCHandleType.Pinned
        );
        *resultJsonPtr = (byte*)_resultHandle.AddrOfPinnedObject();
        *resultJsonLen = bytes.Length;
    }

    // Write `value` as JSON pinned in `handle`, which keeps it for the native
    // caller until the next call of its kind.
    private static unsafe void PinJson<T>(
        ref System.Runtime.InteropServices.GCHandle handle,
        T value,
        byte** resultJsonPtr,
        int* resultJsonLen
    )
    {
        if (handle.IsAllocated)
        {
            handle.Free();
        }

        var bytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(value, JsonOptions));
        handle = System.Runtime.InteropServices.GCHandle.Alloc(
            bytes,
            System.Runtime.InteropServices.GCHandleType.Pinned
        );
        *resultJsonPtr = (byte*)handle.AddrOfPinnedObject();
        *resultJsonLen = bytes.Length;
    }
}
