using System.Globalization;
using System.Reflection;
using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.CompilerServices;
using Acacia.Editor.Graphs;
using Acacia.Editor.Inspection;
using Acacia.Editor.Routes;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Acacia.Engine.Window;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    /// <summary>
    /// One load of the editor assemblies. <see cref="Create"/> loads them and
    /// reads their declaration tables without running any of their code, so
    /// the host can validate the declarations first. <see cref="Start"/> runs
    /// the load-side hooks, enables the tools and reopens the windows a
    /// previous session had open; <see cref="Stop"/> runs the unload-side
    /// hooks, disables the tools, closes the windows, captures their fields
    /// and unloads the assemblies.
    /// </summary>
    internal sealed partial class EditorPluginStartupSession : IDisposable
    {
        private readonly NativeEditorHost _host;
        private readonly bool _hasStatePersistence;
        private readonly IReadOnlyList<EditorWindowState> _savedWindows;
        private readonly string? _projectIdentity;
        private readonly bool _hasProjectCode;
        private EditorHostBridge? _bridge;
        private EditorPluginLoadContext? _loadContext;
        private EditorHookEntry[] _hooks = Array.Empty<EditorHookEntry>();
        private EditorWindowEntry[] _windowTypes = Array.Empty<EditorWindowEntry>();
        private GizmoDrawerEntry[] _gizmos = Array.Empty<GizmoDrawerEntry>();
        private SettingsPageEntry[] _settingsPages = Array.Empty<SettingsPageEntry>();
        private EditorToolEntry[] _toolEntries = Array.Empty<EditorToolEntry>();
        private EditorMenuValidatorEntry[] _validators = Array.Empty<EditorMenuValidatorEntry>();
        private EditorShortcutEntry[] _windowShortcuts = Array.Empty<EditorShortcutEntry>();
        private ManagedBuildProcessors _buildProcessors = ManagedBuildProcessors.Empty;
        private ManagedAssetPostprocessors _assetPostprocessors = ManagedAssetPostprocessors.Empty;
        private ManagedGraphExtensionHost _graphs = ManagedGraphExtensionHost.Empty;
        private Assembly[] _assemblies = Array.Empty<Assembly>();
        private readonly TimeSpan _cancelGrace;
        private readonly unsafe delegate* unmanaged[Cdecl]<ulong, void> _refresh;
        private readonly unsafe delegate* unmanaged[Cdecl]<ulong, uint, void> _setEventSubscriptions;
        private readonly ulong _session;
        private bool _started;
        private volatile bool _notifyWrites;

        private unsafe EditorPluginStartupSession(EditorPluginPaths paths)
        {
            _cancelGrace = TimeSpan.FromMilliseconds(paths.CancelGraceMilliseconds);
            _refresh = _startupRefresh;
            _setEventSubscriptions = _startupEventSubscriptions;
            _session = _startupSessionToken;
            _hasStatePersistence = paths.SavedWindows is not null;
            _savedWindows = paths.SavedWindows ?? Array.Empty<EditorWindowState>();
            _hasProjectCode = paths.Project is not null;
            _projectIdentity = paths.ProjectIdentity
                ?? (paths.Project is null ? null : Path.GetFullPath(paths.Project));
            _host = new NativeEditorHost(
                new CallbackEditorHostTransport(StartupHostCallback),
                NotifyManagedWrite,
                context: new EditorSessionContext(_startupWake, _startupSessionToken),
                onEventSubscriptionsChanged: NotifyEventSubscriptions,
                routeCommandsToHost: () => _notifyWrites && StartupHostCallback() != null
            );
            _bridge = new EditorHostBridge(_host);
            _loadContext = new EditorPluginLoadContext(paths.All);
            Routes = new RouteRegistry(Array.Empty<RouteEntry>(), _host.Context);
        }

        private unsafe void NotifyManagedWrite()
        {
            if (_notifyWrites && _refresh is not null)
                _refresh(_session);
        }

        private unsafe void NotifyEventSubscriptions(uint mask)
        {
            if (_started && _setEventSubscriptions is not null)
                _setEventSubscriptions(_session, mask);
        }

        public EditorStartupDeclarations Declarations { get; private set; } = null!;

        internal ulong DeclarationRevision => _host.DeclarationRevision;

        internal EditorStartupDeclarations CurrentDeclarations()
        {
            Declarations = CreateDeclarations(
                _host.Declarations,
                _assemblies,
                _hooks,
                _gizmos,
                _settingsPages,
                ComponentEditors,
                _buildProcessors.Entries,
                _assetPostprocessors.Entries,
                _graphs,
                Routes.Declarations
            );
            return Declarations;
        }

        internal void ExecuteLocalCommand(string commandId) =>
            Invoke(() =>
            {
                var request = new EditorHostRequest(
                    RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE,
                    new Dictionary<string, object?>(StringComparer.Ordinal) { ["commandId"] = commandId },
                    ExpectedResultType: null
                );
                if (!_host.TryDispatchManaged(request, out var response))
                {
                    response = EditorHostResponse.Failure(
                        EditorHostErrorKind.MissingRoute,
                        $"No editor command is registered with id '{commandId}'."
                    );
                }

                EditorHostBridge.ThrowIfFailed(response);
            });

        internal ManagedEditorWindowHost Windows => _host.Windows;

        internal string? ProjectIdentity => _projectIdentity;

        internal bool HasProject => _projectIdentity is not null;

        internal bool HasProjectCode => _hasProjectCode;

        internal bool SharesProjectIdentity(EditorPluginStartupSession other) =>
            string.Equals(_projectIdentity, other._projectIdentity, StringComparison.Ordinal);

        internal bool SharesProjectWith(EditorPluginStartupSession previous) =>
            SharesProject(previous._hasStatePersistence, previous._projectIdentity);

        internal bool SharesProject(bool hasStatePersistence, string? projectIdentity) =>
            _hasStatePersistence == hasStatePersistence
            && string.Equals(_projectIdentity, projectIdentity, StringComparison.Ordinal);

        internal StoppedWindows CaptureStoppedWindows(IReadOnlyList<EditorWindowState> windows) =>
            new(_hasStatePersistence, _projectIdentity, windows);

        /// <summary>The overlays this session registered and the instances its open viewports hold.</summary>
        internal ManagedEditorOverlayHost Overlays => _host.Overlays;

        /// <summary>The settings pages this session declares and the one Project Settings shows.</summary>
        internal ManagedEditorSettingsPageHost SettingsPages { get; private set; } =
            new(Array.Empty<SettingsPageEntry>(), () => { });

        internal EditorToolHost Tools { get; } = new();

        internal ComponentEditorRegistry ComponentEditors { get; private set; } = null!;

        internal ManagedEditorEventHost Events => _host.Events;

        /// <summary>
        /// The <see cref="Acacia.Editor.Build.BuildProcessor"/> subclasses of the loaded code, in the order they run.
        /// </summary>
        internal IReadOnlyList<Type> BuildProcessorTypes => _buildProcessors.Types;

        /// <summary>
        /// The <see cref="AssetPostprocessor"/> subclasses of the loaded code, in the order they run.
        /// </summary>
        internal IReadOnlyList<Type> AssetPostprocessorTypes => _assetPostprocessors.Types;

        /// <summary>The load context this session unloaded, held weakly, once it has stopped.</summary>
        internal WeakReference? UnloadedContext { get; private set; }

        public static EditorPluginStartupSession Create(EditorPluginPaths paths)
        {
            var session = new EditorPluginStartupSession(paths);
            try
            {
                session.Invoke(() =>
                {
                    BuiltinEditorDeclarations.RegisterDefaults();
                    Func<string, Assembly> load = session._loadContext!.LoadPlugin;
                    var sources = new List<(ComponentEditorLevel Level, Assembly Assembly)>
                    {
                        (ComponentEditorLevel.Engine, typeof(EditorDeclarationTable).Assembly),
                    };
                    sources.AddRange(paths.Packages.Select(path => (ComponentEditorLevel.Package, load(path))));
                    if (paths.Project is not null)
                    {
                        sources.Add((ComponentEditorLevel.Project, load(paths.Project)));
                    }

                    // An assembly listed twice is read once, at its highest
                    // level; the session keeps them in reference order.
                    var levels = sources
                        .GroupBy(source => source.Assembly)
                        .ToDictionary(group => group.Key, group => group.Max(source => source.Level));
                    session._assemblies = ReferenceOrder(levels.Keys.ToArray());
                    var assemblies = session
                        ._assemblies.Select(assembly => (Level: levels[assembly], Assembly: assembly))
                        .ToArray();
                    var enginePackages = paths.EnginePackages.ToHashSet(StringComparer.Ordinal);
                    var tables = assemblies
                        .Select(source =>
                            (
                                source.Level,
                                source.Assembly,
                                Table: EditorDeclarationTable.Read(source.Assembly, enginePackages)
                            )
                        )
                        .Where(source => source.Table is not null)
                        .Select(source => (source.Level, source.Assembly, Table: source.Table!))
                        .ToArray();
                    foreach (var (_, _, table) in tables)
                    {
                        table.Register();
                    }

                    // Sorted by hook, then [ExecutionOrder]; a stable sort keeps
                    // assembly reference order, then each table's type and
                    // method order, for equal keys.
                    session._hooks = tables
                        .SelectMany(source => source.Table.Hooks)
                        .OrderBy(hook => hook.Hook)
                        .ThenBy(hook => hook.Order)
                        .ToArray();
                    session._windowTypes = tables.SelectMany(source => source.Table.Windows).ToArray();
                    session._gizmos = tables.SelectMany(source => source.Table.Gizmos).ToArray();
                    session._settingsPages = tables.SelectMany(source => source.Table.SettingsPages).ToArray();
                    session.SettingsPages = new ManagedEditorSettingsPageHost(
                        session._settingsPages,
                        session.NotifyManagedWrite
                    );
                    session._toolEntries = tables.SelectMany(source => source.Table.Tools).ToArray();
                    session.Routes = new RouteRegistry(
                        tables.SelectMany(source => source.Table.Routes),
                        session._host.Context
                    );
                    session._validators = tables.SelectMany(source => source.Table.Validators).ToArray();
                    session._windowShortcuts = tables.SelectMany(source => source.Table.WindowShortcuts).ToArray();
                    session._buildProcessors = new ManagedBuildProcessors(
                        tables.SelectMany(source => source.Table.BuildProcessors)
                    );
                    session._assetPostprocessors = new ManagedAssetPostprocessors(
                        tables.SelectMany(source => source.Table.AssetPostprocessors)
                    );
                    session._graphs = new ManagedGraphExtensionHost(
                        tables.SelectMany(source => source.Table.GraphSchemas).ToArray(),
                        tables.SelectMany(source => source.Table.GraphLiveAdapters).ToArray(),
                        tables.SelectMany(source => source.Table.GraphNodePreviewProviders).ToArray()
                    );
                    static string Name(Assembly assembly) =>
                        assembly.GetName().Name ?? assembly.FullName ?? string.Empty;
                    session.ComponentEditors = ComponentEditorRegistry.Create(
                        tables.Select(source => (source.Level, Name(source.Assembly), source.Table.ComponentEditors)),
                        tables.Select(source => (source.Level, Name(source.Assembly), source.Table.FieldDrawers)),
                        session.NotifyManagedWrite
                    );
                    session.Declarations = CreateDeclarations(
                        session._host.Declarations,
                        session._assemblies,
                        session._hooks,
                        session._gizmos,
                        session._settingsPages,
                        session.ComponentEditors,
                        session._buildProcessors.Entries,
                        session._assetPostprocessors.Entries,
                        session._graphs,
                        session.Routes.Declarations
                    );
                });
                return session;
            }
            catch
            {
                session.Dispose();
                throw;
            }
        }

        /// <summary>
        /// Run the load side of a reload: <c>[OnCodeLoaded]</c>, restore the
        /// captured window fields, <c>[OnCodeInitializing]</c>, enable the
        /// tools, then reopen the windows, which runs their OnEnable and
        /// CreateGui. The shortcuts limited to a window are bound once the
        /// hooks registered the windows.
        /// </summary>
        public void Start(IReadOnlyList<EditorWindowState>? previous, CodeLoadReason reason = CodeLoadReason.Initial)
        {
            Invoke(() =>
            {
                _started = true;
                NotifyEventSubscriptions(_host.EventSubscriptionMask);
                _host.Windows.BeginInitialization();
                RunLoadHooks(EditorHook.CodeLoaded, reason);
                previous ??= _savedWindows;
                var restored = previous
                    .Select(state => (state.Id, state.DeclarationId, Window: Restore(state)))
                    .ToArray();
                foreach (var (id, declarationId, window) in restored)
                    _host.Windows.StageRestored(id, declarationId, window);
                RunLoadHooks(EditorHook.CodeInitializing, reason);
                Tools.Enable(_toolEntries);
                RegisterWindowShortcuts();
                foreach (var (id, declarationId, window) in restored)
                {
                    try
                    {
                        _host.Windows.Reopen(id, declarationId, window);
                    }
                    catch (Exception error)
                    {
                        EditorReports.Error($"Acacia editor window '{id}' failed to reopen: {error}");
                    }
                }

                _host.Windows.CompleteInitialization();
                NotifyEventSubscriptions(_host.EventSubscriptionMask);
                _notifyWrites = true;

                CurrentDeclarations();
                _host.ResetDeclarationRevision();
            });
        }

        /// <summary>Run one gizmo batch with this session's drawers; the result is camelCase JSON.</summary>
        public byte[] DrawGizmos(byte[] request)
        {
            byte[] result = Array.Empty<byte>();
            Invoke(() => result = GizmoDrawers.Draw(_gizmos, request));
            return result;
        }

        /// <summary>
        /// Run the unload side of a reload: cancel
        /// <see cref="EditorApplication.Stopping"/> and give the work the code
        /// started its grace period to end, then <c>[OnCodeDeinitializing]</c>,
        /// disable the tools, close windows and component sections, destroy
        /// overlays and deactivate settings pages, run
        /// <c>[OnCodeUnloading]</c>, capture window fields, cut off the work
        /// still pending, reporting it to <paramref name="warn"/>, and unload
        /// the assemblies. Returns the captured windows for the next session.
        /// </summary>
        public IReadOnlyList<EditorWindowState> Stop(
            Action<string> warn,
            CodeUnloadReason reason = CodeUnloadReason.Reload,
            Action<IReadOnlyList<EditorWindowState>>? onCaptured = null
        ) => Retire(capture: true, warn, reason, onCaptured);

        /// <summary>Stop for good without persisting captured window state.</summary>
        public void Dispose() =>
            Retire(capture: false, EditorReports.Warn, CodeUnloadReason.Shutdown, onCaptured: null);

        /// <summary>Unload a session whose start failed without overwriting saved window state.</summary>
        internal void Abort() =>
            Retire(capture: false, EditorReports.Warn, CodeUnloadReason.Shutdown, onCaptured: null);

        private IReadOnlyList<EditorWindowState> Retire(
            bool capture,
            Action<string> warn,
            CodeUnloadReason unloadReason,
            Action<IReadOnlyList<EditorWindowState>>? onCaptured
        )
        {
            _notifyWrites = false;
            if (_bridge is null)
            {
                return Array.Empty<EditorWindowState>();
            }

            IReadOnlyList<string> cutOff = Array.Empty<string>();
            var captured = Array.Empty<EditorWindowState>();
            try
            {
                // A cooperative cancellation can take several ticks, so the
                // session runs what resumes for the grace period, but no longer:
                // work that ignores the cancellation cannot keep the code loaded.
                Invoke(() => _host.Context.Stop(_cancelGrace));
                if (_started)
                {
                    Invoke(() =>
                    {
                        _host.Windows.BeginRetirement();
                        RunUnloadHooks(EditorHook.CodeDeinitializing, unloadReason);
                        Tools.Disable();
                        var closed = _host.Windows.CloseAll();
                        ComponentEditors.Close();

                        foreach (var viewport in _host.Overlays.OpenViewports)
                        {
                            try
                            {
                                _host.Overlays.CloseViewport(viewport);
                            }
                            catch (Exception error)
                            {
                                EditorReports.Error($"Acacia editor overlay shutdown failed: {error}");
                            }
                        }

                        try
                        {
                            SettingsPages.Close();
                        }
                        catch (Exception error)
                        {
                            EditorReports.Error($"Acacia editor settings page shutdown failed: {error}");
                        }

                        RunUnloadHooks(EditorHook.CodeUnloading, unloadReason);

                        if (capture)
                        {
                            captured = closed
                                .Select(entry => Capture(entry.Id, entry.DeclarationId, entry.Window))
                                .ToArray();
                            onCaptured?.Invoke(captured);
                        }
                    });
                }
            }
            finally
            {
                // Before the unload: no handler may run once the code is
                // going, and none may keep the load context alive.
                _host.Events.Close();
                if (_started)
                    NotifyEventSubscriptions(0u);
                cutOff = _host.Context.Close();
                _bridge?.Retire();
                _bridge = null;
                _hooks = Array.Empty<EditorHookEntry>();
                _windowTypes = Array.Empty<EditorWindowEntry>();
                _gizmos = Array.Empty<GizmoDrawerEntry>();
                _settingsPages = Array.Empty<SettingsPageEntry>();
                SettingsPages = new ManagedEditorSettingsPageHost(_settingsPages, () => { });
                _toolEntries = Array.Empty<EditorToolEntry>();
                _validators = Array.Empty<EditorMenuValidatorEntry>();
                _windowShortcuts = Array.Empty<EditorShortcutEntry>();
                _buildProcessors = ManagedBuildProcessors.Empty;
                _assetPostprocessors = ManagedAssetPostprocessors.Empty;
                _graphs = ManagedGraphExtensionHost.Empty;
                Routes = new(Array.Empty<RouteEntry>(), _host.Context);
                _assemblies = Array.Empty<Assembly>();
                if (_loadContext is not null)
                {
                    TreeSerializer.ReleaseGameplayAssembly(_loadContext);
                    _loadContext.Unload();
                    UnloadedContext = new WeakReference(_loadContext);
                    _loadContext = null;
                }

                if (cutOff.Count > 0)
                    warn(CutOffMessage(cutOff));
            }

            return captured;
        }

        private string CutOffMessage(IReadOnlyList<string> callbacks) =>
            "Editor code still had work pending when it unloaded, so that work was cut off: "
            + string.Join(", ", callbacks)
            + $". The work had {_cancelGrace.TotalSeconds.ToString(CultureInfo.InvariantCulture)} s to end once "
            + "EditorApplication.Stopping was cancelled; what it awaits never resumes and its finally blocks do "
            + "not run.";

        /// <summary>
        /// Run the <c>[OnExitingEditMode]</c>, <c>[OnExitingPlayMode]</c> or <c>[OnEnteringEditMode]</c> hooks.
        /// </summary>
        public void RunPlayModeHooks(EditorHook hook)
        {
            if (hook is not (EditorHook.ExitingEditMode or EditorHook.ExitingPlayMode or EditorHook.EnteringEditMode))
            {
                throw new ArgumentException($"{hook} is not a play-mode hook.", nameof(hook));
            }

            Invoke(() => RunHooks(hook));
        }

        /// <summary>
        /// The commands a <c>[MenuItem(Validate = true)]</c> validator disables
        /// now. A validator that throws is reported, and its command disabled.
        /// </summary>
        public IReadOnlyList<string> DisabledCommands()
        {
            var disabled = new List<string>();
            Invoke(() =>
            {
                foreach (var validator in _validators)
                {
                    if (disabled.Contains(validator.CommandId))
                    {
                        continue;
                    }

                    bool enabled;
                    try
                    {
                        enabled = validator.Validate();
                    }
                    catch (Exception error)
                    {
                        EditorReports.Error(
                            $"Acacia editor menu validator for '{validator.CommandId}' failed: {error}"
                        );
                        enabled = false;
                    }

                    if (!enabled)
                    {
                        disabled.Add(validator.CommandId);
                    }
                }
            });
            return disabled;
        }

        /// <summary>
        /// Run one stage of the build processors, as the native editor sent it,
        /// and return the ones that threw.
        /// </summary>
        public IReadOnlyList<string> RunBuildProcessors(string stageJson)
        {
            IReadOnlyList<string> failures = Array.Empty<string>();
            Invoke(() => failures = _buildProcessors.Run(stageJson));
            return failures;
        }

        /// <summary>
        /// Run the asset postprocessors with the changes of one import, as the
        /// native editor sent them, and return the ones that threw.
        /// </summary>
        public IReadOnlyList<string> RunAssetPostprocessors(string changesJson)
        {
            IReadOnlyList<string> failures = Array.Empty<string>();
            Invoke(() => failures = _assetPostprocessors.Run(changesJson));
            return failures;
        }

        /// <summary>Run one graph extension operation on this session's declared graph providers.</summary>
        internal string CallGraph(string callJson)
        {
            var reply = string.Empty;
            Invoke(() => reply = _graphs.Call(callJson));
            return reply;
        }

        /// <summary>
        /// Run one asset preview operation on the provider it names. What the
        /// provider throws becomes the reply's error, so the panel shows its
        /// message and not a stack trace.
        /// </summary>
        internal AssetPreviewReply CallAssetPreview(string callJson)
        {
            AssetPreviewReply reply = new();
            Invoke(() =>
            {
                try
                {
                    reply = CallAssetPreview(JsonSerializer.Deserialize<AssetPreviewCall>(callJson, JsonOptions)!);
                }
                catch (Exception error)
                {
                    reply = new AssetPreviewReply(Error: error.Message);
                }
            });
            return reply;
        }

        private AssetPreviewReply CallAssetPreview(AssetPreviewCall call)
        {
            var arguments = call.Arguments;
            var provider = _host.Declarations.PreviewProvider(arguments.Provider)
                ?? throw new InvalidOperationException(
                    $"No asset preview provider '{arguments.Provider}' is registered."
                );
            switch (call.Operation)
            {
                case "assetPreviewOpen":
                    return AssetPreviewReply.Of(
                        provider.CallOpen(
                            new AssetPreviewRequest(
                                arguments.Request,
                                arguments.Project
                                    ?? throw new InvalidOperationException("An asset preview open has no project."),
                                arguments.Asset?.ToAsset()
                                    ?? throw new InvalidOperationException("An asset preview open has no asset.")
                            )
                        )
                    );
                case "assetPreviewPoll":
                    return AssetPreviewReply.Of(provider.CallPoll(arguments.Request));
                case "assetPreviewRelease":
                    provider.CallRelease(arguments.Request);
                    return new AssetPreviewReply();
                default:
                    throw new InvalidOperationException($"Unknown asset preview operation '{call.Operation}'.");
            }
        }

        /// <summary>Present the canvases the editor mounted: the windows' and the inspector GUIs'.</summary>
        internal void Present(
            IReadOnlyDictionary<string, ulong> canvases,
            IReadOnlyDictionary<string, WireUIEvent[]>? events,
            IReadOnlyDictionary<string, ulong> instances
        )
        {
            _host.Windows.Present(canvases, events, instances);
            ComponentEditors.Present(canvases, events, instances);
        }

        /// <summary>Run the <see cref="EditorEvents"/> handlers for one event the native editor sent.</summary>
        public void RaiseEvent(string eventJson) => Invoke(() => _host.Events.Raise(eventJson));

        /// <summary>
        /// Run one editor tick of this session on the thread that owns it: the
        /// calls its code delayed, its update handlers and what it awaited and
        /// has resumed.
        /// </summary>
        internal EditorSessionContext.SessionTick Tick()
        {
            var tick = default(EditorSessionContext.SessionTick);
            Invoke(() => tick = _host.Context.Tick());
            return tick;
        }

        // The callback runs with the session's context current, so what it
        // awaits resumes on the session thread at a later tick.
        internal void Invoke(Action callback)
        {
            ObjectDisposedException.ThrowIf(_bridge is null, this);
            using var scope = EditorApi.InstallBridge(_bridge);
            using var pluginScope = ScriptRuntime.EnterEditorPluginContext();
            _host.Context.Run(callback);
        }

        // A failing hook is reported and the rest still run, so one broken
        // extension cannot keep the others from loading or unloading.
        private void RunHooks(EditorHook hook) => RunHooks(hook, static entry => entry.Invoke());

        private void RunLoadHooks(EditorHook hook, CodeLoadReason reason) =>
            RunHooks(hook, entry => entry.InvokeLoad(reason));

        private void RunUnloadHooks(EditorHook hook, CodeUnloadReason reason) =>
            RunHooks(hook, entry => entry.InvokeUnload(reason));

        private void RunHooks(EditorHook hook, Action<EditorHookEntry> invoke)
        {
            foreach (var entry in _hooks)
            {
                if (entry.Hook != hook)
                {
                    continue;
                }

                var name = $"hook [On{hook}] {entry.TypeName}.{entry.MethodName}";
                using var callback = EditorSessionContext.Running(name);
                try
                {
                    invoke(entry);
                }
                catch (Exception error)
                {
                    EditorReports.Error($"Acacia editor {name} failed: {error}");
                }
            }
        }

        // A [Shortcut(Context = typeof(W))] names a window type; the chord is
        // bound to each window id registered with that type.
        private void RegisterWindowShortcuts()
        {
            foreach (var shortcut in _windowShortcuts)
            {
                var ids = _host.Windows.WindowIds(shortcut.Context!).ToArray();
                if (ids.Length == 0)
                {
                    EditorReports.Error(
                        $"Acacia editor shortcut '{shortcut.Shortcut}' for '{shortcut.CommandId}' names window "
                            + $"{shortcut.Context!.FullName}, which no editor code registered; the shortcut is left "
                            + "out."
                    );
                    continue;
                }

                foreach (var id in ids)
                {
                    try
                    {
                        EditorCommandRegistry.RegisterShortcut(
                            new ShortcutBinding(shortcut.CommandId, shortcut.Shortcut, id)
                        );
                    }
                    catch (Exception error)
                    {
                        EditorReports.Error(
                            $"Acacia editor shortcut '{shortcut.Shortcut}' for '{shortcut.CommandId}' was not bound: "
                                + $"{error.Message}"
                        );
                    }
                }
            }
        }

        private EditorWindowState Capture(string id, string declarationId, EditorWindow window)
        {
            var type = window.GetType();
            var entry = _windowTypes.FirstOrDefault(candidate => candidate.WindowType == type);
            byte[] payload = Array.Empty<byte>();
            try
            {
                if (entry is not null)
                    payload = entry.Capture(window);
            }
            catch (Exception error)
            {
                EditorReports.Warn($"Acacia editor window '{id}' state could not be captured: {error.Message}");
            }

            EditorWindowProperties? properties = CaptureBaseProperties(id, window);
            return new EditorWindowState(id, declarationId, WindowTypeKey(type), payload, properties);
        }

        private static EditorWindowProperties? CaptureBaseProperties(string id, EditorWindow window)
        {
            EditorWindow.Baseline baseline = window.ConstructedBaseline;
            string? title = !string.Equals(window.Title, baseline.Title, StringComparison.Ordinal)
                ? window.Title
                : null;
            EditorWindowSize? minSize = null;
            if (!EditorWindow.SameVector(window.MinSize, baseline.MinSize))
            {
                if (float.IsFinite(window.MinSize.X) && float.IsFinite(window.MinSize.Y))
                    minSize = new EditorWindowSize(window.MinSize.X, window.MinSize.Y);
                else
                    EditorReports.Warn($"Acacia editor window '{id}' minimum size is invalid and was not saved.");
            }

            EditorWindowMaxSize? maxSize = null;
            if (!EditorWindow.SameVector(window.MaxSize, baseline.MaxSize))
            {
                if (
                    !float.IsNaN(window.MaxSize.X)
                    && !float.IsNaN(window.MaxSize.Y)
                    && !float.IsNegativeInfinity(window.MaxSize.X)
                    && !float.IsNegativeInfinity(window.MaxSize.Y)
                )
                    maxSize = new EditorWindowMaxSize(
                        float.IsFinite(window.MaxSize.X) ? window.MaxSize.X : null,
                        float.IsFinite(window.MaxSize.Y) ? window.MaxSize.Y : null
                    );
                else
                    EditorReports.Warn($"Acacia editor window '{id}' maximum size is invalid and was not saved.");
            }

            bool? hasUnsavedChanges =
                window.HasUnsavedChanges != baseline.HasUnsavedChanges ? window.HasUnsavedChanges : null;
            long? updateIntervalTicks =
                window.UpdateInterval != baseline.UpdateInterval ? window.UpdateInterval.Ticks : null;
            var properties = new EditorWindowProperties(
                title,
                minSize,
                maxSize,
                hasUnsavedChanges,
                updateIntervalTicks
            );
            return properties.HasAny ? properties : null;
        }

        private static string WindowTypeKey(Type type) =>
            type.Assembly.GetName().Name + ":" + (type.FullName ?? type.Name);

        // A new instance of the reloaded window type with its captured value
        // tree read back strictly; null when the type is gone, has no
        // parameterless constructor or the tree no longer fits, so the window
        // reopens fresh.
        private EditorWindow? Restore(EditorWindowState state)
        {
            var entry = _windowTypes.FirstOrDefault(candidate =>
                string.Equals(WindowTypeKey(candidate.WindowType), state.TypeName, StringComparison.Ordinal)
            );
            if (entry?.Create is null)
            {
                return null;
            }

            EditorWindow window;
            try
            {
                window = _host.Windows.RestorationTarget(state.Id, state.DeclarationId, entry.WindowType)
                    ?? entry.Create();
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor window '{state.Id}' could not be recreated: {error}");
                return null;
            }

            window.RecordConstructedBaseline();

            try
            {
                if (state.Payload.Length != 0)
                    entry.Restore(window, state.Payload);
            }
            catch (Exception error)
            {
                string at = error is TreeValueException { Path.Length: > 0 } tree ? $"'{tree.Path}'" : "the root";
                string detail = error is TreeValueException value ? value.Detail : error.Message;
                EditorReports.Warn(
                    $"Acacia editor window '{state.Id}' ({entry.WindowType.FullName}) state was dropped at {at} "
                        + $"({detail.TrimEnd('.')}); the window opens with its defaults."
                );
                return null;
            }

            if (state.Properties is { HasAny: true } properties)
            {
                window.RestoreBaseProperties(
                    properties.Title,
                    properties.MinSize is { } min ? new System.Numerics.Vector2(min.Width, min.Height) : null,
                    properties.MaxSize is { } max
                        ? new System.Numerics.Vector2(
                            max.Width ?? float.PositiveInfinity,
                            max.Height ?? float.PositiveInfinity
                        )
                        : null,
                    properties.HasUnsavedChanges,
                    properties.UpdateIntervalTicks is { } ticks ? TimeSpan.FromTicks(ticks) : null
                );
            }

            return window;
        }

        // Each assembly after the loaded assemblies it references, keeping the
        // given order where references do not decide it.
        private static Assembly[] ReferenceOrder(IReadOnlyList<Assembly> loaded)
        {
            var ordered = new List<Assembly>(loaded.Count);
            var visiting = new HashSet<Assembly>();
            void Visit(Assembly assembly)
            {
                if (ordered.Contains(assembly) || !visiting.Add(assembly))
                {
                    return;
                }

                foreach (var reference in assembly.GetReferencedAssemblies())
                {
                    var match = loaded.FirstOrDefault(candidate =>
                        AssemblyName.ReferenceMatchesDefinition(reference, candidate.GetName())
                    );
                    if (match is not null)
                    {
                        Visit(match);
                    }
                }

                ordered.Add(assembly);
            }

            foreach (var assembly in loaded)
            {
                Visit(assembly);
            }

            return ordered.ToArray();
        }
    }

    internal sealed record EditorWindowSize(float Width, float Height);

    internal sealed record EditorWindowMaxSize(float? Width, float? Height);

    /// <summary>Base <see cref="EditorWindow"/> properties changed after construction.</summary>
    internal sealed record EditorWindowProperties(
        string? Title = null,
        EditorWindowSize? MinSize = null,
        EditorWindowMaxSize? MaxSize = null,
        bool? HasUnsavedChanges = null,
        long? UpdateIntervalTicks = null
    )
    {
        internal bool HasAny =>
            Title is not null
            || MinSize is not null
            || MaxSize is not null
            || HasUnsavedChanges is not null
            || UpdateIntervalTicks is not null;
    }

    /// <summary>A window open when its session stopped, with its fields as an AVAL value tree.</summary>
    internal sealed record EditorWindowState(
        string Id,
        string DeclarationId,
        string TypeName,
        byte[] Payload,
        EditorWindowProperties? Properties = null
    );
}
