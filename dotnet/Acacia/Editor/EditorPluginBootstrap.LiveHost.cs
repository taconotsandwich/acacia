using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? _startupError;

    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupError))]
    public static unsafe int ReadStartupError(byte* output, int capacity)
    {
        var bytes = _startupError;
        if (bytes is null)
            return 0;
        if (output is null && capacity == 0)
            return bytes.Length;
        if (output is null || capacity < bytes.Length)
            return -1;
        bytes.CopyTo(new Span<byte>(output, capacity));
        _startupError = null;
        return bytes.Length;
    }

    [ThreadStatic]
    private static unsafe delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> _startupHostCallback;

    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupHost))]
    public static unsafe void BindStartupHost(delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> callback) =>
        _startupHostCallback = callback;

    private static unsafe delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> StartupHostCallback() =>
        _startupHostCallback;

    [ThreadStatic]
    private static unsafe delegate* unmanaged[Cdecl]<ulong, void> _startupWake;

    [ThreadStatic]
    private static unsafe delegate* unmanaged[Cdecl]<ulong, void> _startupRefresh;

    [ThreadStatic]
    private static ulong _startupSessionToken;

    [ThreadStatic]
    private static unsafe delegate* unmanaged[Cdecl]<ulong, uint, void> _startupEventSubscriptions;

    /// <summary>
    /// Bind the calls that wake and mark the session thread <paramref name="session"/>
    /// names. The session this thread loads next calls <paramref name="wake"/>
    /// when its code queues work for the next tick, and <paramref name="refresh"/>
    /// when a write C# serves itself changes managed editor state.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupWake))]
    public static unsafe void BindStartupWake(
        delegate* unmanaged[Cdecl]<ulong, void> wake,
        delegate* unmanaged[Cdecl]<ulong, void> refresh,
        ulong session
    )
    {
        _startupWake = wake;
        _startupRefresh = refresh;
        _startupSessionToken = session;
    }

    /// <summary>
    /// Bind the callback the active startup session invokes whenever its
    /// subscribed editor event kind bitmask changes.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupEventSubscriptions))]
    public static unsafe void BindStartupEventSubscriptions(
        delegate* unmanaged[Cdecl]<ulong, uint, void> setSubscriptions
    ) => _startupEventSubscriptions = setSubscriptions;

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
    private static System.Runtime.InteropServices.GCHandle _routeResponse;

    /// <summary>
    /// Serve one route the loaded session's C# editor code answers. The request
    /// is JSON <c>{api, arguments}</c>; the answer is an editor host response
    /// in a buffer that stays pinned until this thread's next call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(DispatchStartupRoute))]
    public static unsafe int DispatchStartupRoute(byte* request, int length, byte** output, int* outputLength)
    {
        object? response = null;
        var code = WithStartupSession(request, length, (session, json) => response = session.DispatchRoute(json));
        if (code == 0)
            PinJson(ref _routeResponse, response, output, outputLength);
        return code;
    }

    internal sealed partial class EditorPluginStartupSession
    {
        /// <summary>
        /// Serves a route for a caller outside the C# editor code. Its JSON
        /// names an open window by its id and a window type by its full name.
        /// </summary>
        internal object DispatchRoute(string json)
        {
            object? answer = null;
            Invoke(() =>
            {
                using var document = JsonDocument.Parse(json);
                var root = document.RootElement;
                var api = root.GetProperty("api").GetString() ?? throw new JsonException("Missing api");
                var response = ServeRoute(api, root.GetProperty("arguments"));
                answer = new
                {
                    Value = RouteValue(response.Value),
                    Error = response.Error is { } error
                        ? new { Kind = NativeEditorHostWire.WireName(error.Kind), error.Message }
                        : null,
                    Message = "",
                    RefreshHints = Array.Empty<string>(),
                };
            });
            return answer!;
        }

        private EditorHostResponse ServeRoute(string api, JsonElement arguments)
        {
            if (_host.Routes.Accepts(api))
            {
                Dictionary<string, object?> wire;
                try
                {
                    wire = DecodeWireArguments(arguments);
                }
                catch (Exception error) when (error is ArgumentException or JsonException)
                {
                    return EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, error.Message);
                }

                return _host.TryDispatchManaged(new EditorHostRequest(api, wire, null), out var routed)
                    ? routed
                    : EditorHostResponse.Failure(
                        EditorHostErrorKind.MissingRoute,
                        $"C# editor code does not serve the route '{api}'."
                    );
            }

            if (!_host.HandlesBuiltinRoute(api))
            {
                return EditorHostResponse.Failure(
                    EditorHostErrorKind.MissingRoute,
                    $"C# editor code does not serve the route '{api}'."
                );
            }

            Dictionary<string, object?> decoded;
            try
            {
                decoded = arguments
                    .EnumerateObject()
                    .Where(argument => argument.Value.ValueKind != JsonValueKind.Null)
                    .ToDictionary(
                        argument => argument.Name,
                        argument => RouteArgument(api, argument),
                        StringComparer.Ordinal
                    );
            }
            catch (ArgumentException error)
            {
                return EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, error.Message);
            }

            return _host.TryDispatchManaged(new EditorHostRequest(api, decoded, null), out var response)
                ? response
                : EditorHostResponse.Failure(
                    EditorHostErrorKind.MissingRoute,
                    $"C# editor code does not serve the route '{api}'."
                );
        }

        private static Dictionary<string, object?> DecodeWireArguments(JsonElement arguments)
        {
            if (arguments.ValueKind != JsonValueKind.Object)
                throw new ArgumentException("Route arguments must be a JSON object.");
            var decoded = new Dictionary<string, object?>(StringComparer.Ordinal);
            foreach (var argument in arguments.EnumerateObject())
            {
                decoded[argument.Name] = JsonSerializer.Deserialize<EditorHostWireValue>(argument.Value)
                    ?? EditorHostWireValue.Null();
            }

            return decoded;
        }

        private object? RouteArgument(string api, JsonProperty argument)
        {
            var value = argument.Value;
            switch (argument.Name)
            {
                case "windowType":
                    var type = RouteText(value, argument.Name);
                    return Windows.RegisteredType(type)
                        ?? throw new ArgumentException($"No editor window of type '{type}' is registered.");
                case "window":
                    var id = RouteText(value, argument.Name);
                    return Windows.OpenWindow(id) ?? throw new ArgumentException($"Editor window '{id}' is not open.");
                case "context" when api == RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE:
                    return new CommandContext(RouteField(value, "commandId"), RouteTexts(value));
                case "context":
                    var asset = RouteField(value, "asset");
                    return new AssetActionContext(
                        RouteField(value, "actionId"),
                        AssetId.TryParse(asset, out var parsed)
                            ? parsed
                            : throw new ArgumentException($"'{asset}' is not an asset id."),
                        RouteField(value, "path"),
                        RouteTexts(value)
                    );
                default:
                    return RouteText(value, argument.Name);
            }
        }

        private static string RouteText(JsonElement value, string name) =>
            value.ValueKind == JsonValueKind.String
                ? value.GetString()!
                : throw new ArgumentException($"'{name}' must be a string.");

        private static string RouteField(JsonElement context, string name) =>
            context.TryGetProperty(name, out var value)
                ? RouteText(value, name)
                : throw new ArgumentException($"'context' needs '{name}'.");

        private static Dictionary<string, string> RouteTexts(JsonElement context)
        {
            if (!context.TryGetProperty("arguments", out var arguments) || arguments.ValueKind == JsonValueKind.Null)
                return new(StringComparer.Ordinal);
            if (arguments.ValueKind != JsonValueKind.Object)
                throw new ArgumentException("'arguments' must be an object of strings.");
            return arguments
                .EnumerateObject()
                .ToDictionary(
                    argument => argument.Name,
                    argument => RouteText(argument.Value, argument.Name),
                    StringComparer.Ordinal
                );
        }

        private object? RouteValue(object? value) =>
            value switch
            {
                EditorWindow window => Windows.OpenId(window),
                IEnumerable<EditorWindowDescriptor> windows => windows.Select(ToDto).ToArray(),
                IEnumerable<CommandDescriptor> commands => commands.Select(ToDto).ToArray(),
                IEnumerable<MenuItemDescriptor> items => items.Select(ToDto).ToArray(),
                IEnumerable<ShortcutBinding> shortcuts => shortcuts.Select(ToDto).ToArray(),
                IEnumerable<NodeCreationDescriptor> entries => entries.Select(ToDto).ToArray(),
                IEnumerable<EditorToolDescriptor> tools => tools.Select(ToDto).ToArray(),
                IEnumerable<AssetActionDescriptor> actions => actions.Select(ToDto).ToArray(),
                IEnumerable<AssetPreviewProviderDescriptor> providers => providers.Select(ToDto).ToArray(),
                IEnumerable<EditorOverlayDescriptor> overlays => overlays.Select(ToDto).ToArray(),
                _ => value,
            };
    }

    [ThreadStatic]
    private static byte[]? _windowSnapshot;

    [ThreadStatic]
    private static byte[]? _declarationsSnapshot;

    [ThreadStatic]
    private static byte[]? _overlaySnapshot;

    [ThreadStatic]
    private static byte[]? _settingsPageSnapshot;

    [UnmanagedCallersOnly(EntryPoint = nameof(RetireStartupWindow))]
    public static unsafe int RetireStartupWindow(byte* input, int length) =>
        InvokeStartupString(input, length, id => _startupSession!.Windows.Retire(id));

    [UnmanagedCallersOnly(EntryPoint = nameof(CompleteStartupWindowClose))]
    public static unsafe int CompleteStartupWindowClose(byte* input, int length) =>
        InvokeStartupString(input, length, json =>
        {
            using var request = JsonDocument.Parse(json);
            var root = request.RootElement;
            _startupSession!.Windows.CompleteClose(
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
            _startupSession!.Windows.SetVisibility(
                JsonSerializer.Deserialize<string[]>(json, JsonOptions)
                    ?? throw new ArgumentException("Window visibility must be an array.")
            )
        );

    [UnmanagedCallersOnly(EntryPoint = nameof(FocusStartupWindow))]
    public static unsafe int FocusStartupWindow(byte* input, int length) => InvokeStartupString(input, length, json =>
        {
            using var request = JsonDocument.Parse(json);
            _startupSession!.Windows.SetFocus(
                request.RootElement.GetProperty("previous").GetString(),
                request.RootElement.GetProperty("current").GetString()
            );
        });

    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupWindows))]
    public static unsafe int ReadStartupWindows(byte* output, int capacity) =>
        ReadStartupSnapshot(
            output,
            capacity,
            ref _windowSnapshot,
            session =>
                JsonSerializer.SerializeToUtf8Bytes(session.Windows.Snapshot(session.DeclarationRevision), JsonOptions),
            "window"
        );

    /// <summary>
    /// Return the active startup session's current declaration revision, or
    /// <see cref="ulong.MaxValue"/> when no startup session is loaded.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupDeclarationRevision))]
    public static ulong ReadStartupDeclarationRevision()
    {
        lock (StartupGate)
        {
            return _startupSession is { } session ? session.DeclarationRevision : ulong.MaxValue;
        }
    }

    /// <summary>
    /// Read the active session's current declaration document as camelCase JSON,
    /// in the same two calls as <see cref="ReadStartupWindows"/>.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupDeclarations))]
    public static unsafe int ReadStartupDeclarations(byte* output, int capacity) =>
        ReadStartupSnapshot(
            output,
            capacity,
            ref _declarationsSnapshot,
            session => JsonSerializer.SerializeToUtf8Bytes(session.CurrentDeclarations(), JsonOptions),
            "declarations"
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
            ref _overlaySnapshot,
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
            ref _settingsPageSnapshot,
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
                _startupError = null;
                byte[]? taken = null;
                lock (StartupGate)
                {
                    var session = _startupSession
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
            _startupError = System.Text.Encoding.UTF8.GetBytes(error.ToString());
            Console.Error.WriteLine($"Acacia editor {what} snapshot failed: " + error);
            return -2;
        }
    }

    [ThreadStatic]
    private static byte[]? _gizmoResult;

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
                _startupError = null;
                _gizmoResult = null;
                var batch = new ReadOnlySpan<byte>(request, length).ToArray();
                lock (StartupGate)
                {
                    if (_startupSession is null)
                        throw new InvalidOperationException("No managed editor startup session is loaded.");
                    _gizmoResult = _startupSession.DrawGizmos(batch);
                }
                return _gizmoResult.Length;
            }

            if (output is null || _gizmoResult is null || capacity < _gizmoResult.Length)
                return -1;
            var bytes = _gizmoResult;
            _gizmoResult = null;
            bytes.CopyTo(new Span<byte>(output, capacity));
            return bytes.Length;
        }
        catch (Exception error)
        {
            _gizmoResult = null;
            _startupError = System.Text.Encoding.UTF8.GetBytes(error.ToString());
            return -2;
        }
    }
}
