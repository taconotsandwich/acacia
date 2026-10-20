using System.Reflection;
using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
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
    internal sealed class EditorPluginStartupSession : IDisposable
    {
        private readonly NativeEditorHost host;
        private IEditorBridge? bridge;
        private EditorPluginLoadContext? loadContext;
        private EditorHookEntry[] hooks = Array.Empty<EditorHookEntry>();
        private EditorWindowEntry[] windowTypes = Array.Empty<EditorWindowEntry>();
        private GizmoDrawerEntry[] gizmos = Array.Empty<GizmoDrawerEntry>();
        private SettingsPageEntry[] settingsPages = Array.Empty<SettingsPageEntry>();
        private EditorToolEntry[] toolEntries = Array.Empty<EditorToolEntry>();
        private EditorMenuValidatorEntry[] validators = Array.Empty<EditorMenuValidatorEntry>();
        private EditorShortcutEntry[] windowShortcuts = Array.Empty<EditorShortcutEntry>();
        private ManagedBuildProcessors buildProcessors = ManagedBuildProcessors.Empty;
        private ManagedAssetPostprocessors assetPostprocessors = ManagedAssetPostprocessors.Empty;
        private Assembly[] assemblies = Array.Empty<Assembly>();
        private bool started;

        private EditorPluginStartupSession(EditorPluginPaths paths)
        {
            host = new NativeEditorHost(new CallbackEditorHostTransport(() => startupHostCallback));
            bridge = new EditorHostBridge(host);
            loadContext = new EditorPluginLoadContext(paths.All);
        }

        public EditorStartupDeclarations Declarations { get; private set; } = null!;

        internal ManagedEditorWindowHost Windows => host.Windows;

        /// <summary>The overlays this session registered and the instances its open viewports hold.</summary>
        internal ManagedEditorOverlayHost Overlays => host.Overlays;

        internal EditorToolHost Tools { get; } = new();

        internal ComponentEditorRegistry ComponentEditors { get; private set; } = null!;

        internal ManagedEditorEventHost Events => host.Events;

        /// <summary>The <see cref="Acacia.Editor.Build.BuildProcessor"/> subclasses of the loaded code, in the order they run.</summary>
        internal IReadOnlyList<Type> BuildProcessorTypes => buildProcessors.Types;

        /// <summary>The <see cref="AssetPostprocessor"/> subclasses of the loaded code, in the order they run.</summary>
        internal IReadOnlyList<Type> AssetPostprocessorTypes => assetPostprocessors.Types;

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
                    Func<string, Assembly> load = session.loadContext!.LoadPlugin;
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
                    session.assemblies = ReferenceOrder(levels.Keys.ToArray());
                    var assemblies = session.assemblies
                        .Select(assembly => (Level: levels[assembly], Assembly: assembly))
                        .ToArray();
                    var tables = assemblies
                        .Select(source => (source.Level, source.Assembly, Table: EditorDeclarationTable.Read(source.Assembly)))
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
                    session.hooks = tables
                        .SelectMany(source => source.Table.Hooks)
                        .OrderBy(hook => hook.Hook)
                        .ThenBy(hook => hook.Order)
                        .ToArray();
                    session.windowTypes = tables.SelectMany(source => source.Table.Windows).ToArray();
                    session.gizmos = tables.SelectMany(source => source.Table.Gizmos).ToArray();
                    session.settingsPages = tables.SelectMany(source => source.Table.SettingsPages).ToArray();
                    session.toolEntries = tables.SelectMany(source => source.Table.Tools).ToArray();
                    session.validators = tables.SelectMany(source => source.Table.Validators).ToArray();
                    session.windowShortcuts = tables.SelectMany(source => source.Table.WindowShortcuts).ToArray();
                    session.buildProcessors = new ManagedBuildProcessors(
                        tables.SelectMany(source => source.Table.BuildProcessors));
                    session.assetPostprocessors = new ManagedAssetPostprocessors(
                        tables.SelectMany(source => source.Table.AssetPostprocessors));
                    session.ComponentEditors = ComponentEditorRegistry.Create(tables.Select(source => (
                        source.Level,
                        source.Assembly.GetName().Name ?? source.Assembly.FullName ?? string.Empty,
                        source.Table.ComponentEditors)));
                    session.Declarations = CreateDeclarations(
                        session.assemblies,
                        session.hooks,
                        session.gizmos,
                        session.settingsPages,
                        session.ComponentEditors.Declarations,
                        session.buildProcessors.Types,
                        session.assetPostprocessors.Types);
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
        /// CreateGUI. The shortcuts limited to a window are bound once the
        /// hooks registered the windows.
        /// </summary>
        public void Start(IReadOnlyList<EditorWindowState> previous)
        {
            Invoke(() =>
            {
                started = true;
                RunHooks(EditorHook.CodeLoaded);
                var restored = previous.Select(state => (state.Id, state.DeclarationId, Window: Restore(state))).ToArray();
                RunHooks(EditorHook.CodeInitializing);
                Tools.Enable(toolEntries);
                RegisterWindowShortcuts();
                foreach (var (id, declarationId, window) in restored)
                {
                    try
                    {
                        host.Windows.Reopen(id, declarationId, window);
                    }
                    catch (Exception error)
                    {
                        EditorReports.Error($"Acacia editor window '{id}' failed to reopen: {error}");
                    }
                }

                Declarations = CreateDeclarations(
                    assemblies,
                    hooks,
                    gizmos,
                    settingsPages,
                    ComponentEditors.Declarations,
                    buildProcessors.Types,
                    assetPostprocessors.Types);
            });
        }

        /// <summary>Run one gizmo batch with this session's drawers; the result is camelCase JSON.</summary>
        public byte[] DrawGizmos(byte[] request)
        {
            byte[] result = Array.Empty<byte>();
            Invoke(() => result = GizmoDrawers.Draw(gizmos, request));
            return result;
        }

        /// <summary>
        /// Run the unload side of a reload: <c>[OnCodeDeinitializing]</c>,
        /// disable the tools, close the windows (OnDisable), capture their
        /// fields, then <c>[OnCodeUnloading]</c>, and unload the assemblies.
        /// Returns the captured windows for the next session.
        /// </summary>
        public IReadOnlyList<EditorWindowState> Stop() => Retire(capture: true);

        /// <summary>Stop for good: the same hooks and unload, with nothing captured.</summary>
        public void Dispose() => Retire(capture: false);

        private IReadOnlyList<EditorWindowState> Retire(bool capture)
        {
            if (bridge is null)
            {
                return Array.Empty<EditorWindowState>();
            }

            var captured = Array.Empty<EditorWindowState>();
            try
            {
                if (started)
                {
                    Invoke(() =>
                    {
                        host.Windows.BeginRetirement();
                        RunHooks(EditorHook.CodeDeinitializing);
                        Tools.Disable();
                        var closed = host.Windows.CloseAll();
                        if (capture)
                        {
                            captured = closed.Select(entry => Capture(entry.Id, entry.DeclarationId, entry.Window)).ToArray();
                        }

                        foreach (var viewport in host.Overlays.OpenViewports)
                        {
                            try
                            {
                                host.Overlays.CloseViewport(viewport);
                            }
                            catch (Exception error)
                            {
                                Console.Error.WriteLine("Acacia editor overlay shutdown failed: " + error);
                            }
                        }

                        RunHooks(EditorHook.CodeUnloading);
                    });
                }
            }
            finally
            {
                // Before the unload: no handler may run once the code is
                // going, and none may keep the load context alive.
                host.Events.Close();
                bridge = null;
                hooks = Array.Empty<EditorHookEntry>();
                windowTypes = Array.Empty<EditorWindowEntry>();
                gizmos = Array.Empty<GizmoDrawerEntry>();
                settingsPages = Array.Empty<SettingsPageEntry>();
                toolEntries = Array.Empty<EditorToolEntry>();
                validators = Array.Empty<EditorMenuValidatorEntry>();
                windowShortcuts = Array.Empty<EditorShortcutEntry>();
                buildProcessors = ManagedBuildProcessors.Empty;
                assetPostprocessors = ManagedAssetPostprocessors.Empty;
                assemblies = Array.Empty<Assembly>();
                if (loadContext is not null)
                {
                    loadContext.Unload();
                    UnloadedContext = new WeakReference(loadContext);
                    loadContext = null;
                }
            }

            return captured;
        }

        /// <summary>Run the <c>[OnExitingEditMode]</c>, <c>[OnExitingPlayMode]</c> or <c>[OnEnteringEditMode]</c> hooks.</summary>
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
                foreach (var validator in validators)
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
                            $"Acacia editor menu validator for '{validator.CommandId}' failed: {error}");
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
            Invoke(() => failures = buildProcessors.Run(stageJson));
            return failures;
        }

        /// <summary>
        /// Run the asset postprocessors with the changes of one import, as the
        /// native editor sent them, and return the ones that threw.
        /// </summary>
        public IReadOnlyList<string> RunAssetPostprocessors(string changesJson)
        {
            IReadOnlyList<string> failures = Array.Empty<string>();
            Invoke(() => failures = assetPostprocessors.Run(changesJson));
            return failures;
        }

        /// <summary>Run the <see cref="EditorEvents"/> handlers for one event the native editor sent.</summary>
        public void RaiseEvent(string eventJson) => Invoke(() => host.Events.Raise(eventJson));

        internal void Invoke(Action callback)
        {
            ObjectDisposedException.ThrowIf(bridge is null, this);
            using var scope = EditorApi.InstallBridge(bridge);
            using var pluginScope = ScriptRuntime.EnterEditorPluginContext();
            callback();
        }

        // A failing hook is reported and the rest still run, so one broken
        // extension cannot keep the others from loading or unloading.
        private void RunHooks(EditorHook hook)
        {
            foreach (var entry in hooks)
            {
                if (entry.Hook != hook)
                {
                    continue;
                }

                try
                {
                    entry.Run();
                }
                catch (Exception error)
                {
                    EditorReports.Error(
                        $"Acacia editor hook [On{hook}] {entry.TypeName}.{entry.MethodName} failed: {error}");
                }
            }
        }

        // A [Shortcut(Context = typeof(W))] names a window type; the chord is
        // bound to each window id registered with that type.
        private void RegisterWindowShortcuts()
        {
            foreach (var shortcut in windowShortcuts)
            {
                var ids = host.Windows.WindowIds(shortcut.Context!).ToArray();
                if (ids.Length == 0)
                {
                    EditorReports.Error(
                        $"Acacia editor shortcut '{shortcut.Shortcut}' for '{shortcut.CommandId}' names window " +
                        $"{shortcut.Context!.FullName}, which no editor code registered; the shortcut is left out.");
                    continue;
                }

                foreach (var id in ids)
                {
                    try
                    {
                        EditorCommands.RegisterShortcut(new ShortcutBinding(shortcut.CommandId, shortcut.Shortcut, id));
                    }
                    catch (Exception error)
                    {
                        EditorReports.Error(
                            $"Acacia editor shortcut '{shortcut.Shortcut}' for '{shortcut.CommandId}' was not bound: {error.Message}");
                    }
                }
            }
        }

        private EditorWindowState Capture(string id, string declarationId, EditorWindow window)
        {
            var type = window.GetType();
            var fields = new Dictionary<string, string>(StringComparer.Ordinal);
            var entry = windowTypes.FirstOrDefault(candidate => candidate.WindowType == type);
            if (entry is not null)
            {
                // A fresh options instance per window, so no serializer cache
                // outlives the load context being unloaded.
                var options = new JsonSerializerOptions { IncludeFields = true };
                foreach (var field in entry.Fields)
                {
                    try
                    {
                        fields[field.Key] = JsonSerializer.Serialize(
                            field.Field.GetValue(window),
                            field.Field.FieldType,
                            options);
                    }
                    catch (Exception error)
                    {
                        EditorReports.Warn(
                            $"Acacia editor window '{id}' field {field.Key} was not kept across the reload: {error.Message}");
                    }
                }
            }

            return new EditorWindowState(id, declarationId, type.FullName ?? type.Name, fields);
        }

        // A new instance of the reloaded window type with the captured fields
        // that still exist and still read back; null when the type is gone or
        // has no parameterless constructor, so the window reopens fresh.
        private EditorWindow? Restore(EditorWindowState state)
        {
            var entry = windowTypes.FirstOrDefault(candidate =>
                string.Equals(candidate.WindowType.FullName, state.TypeName, StringComparison.Ordinal));
            if (entry?.Create is null)
            {
                return null;
            }

            EditorWindow window;
            try
            {
                window = entry.Create();
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor window '{state.Id}' could not be recreated: {error}");
                return null;
            }

            var options = new JsonSerializerOptions { IncludeFields = true };
            foreach (var field in entry.Fields)
            {
                if (!state.Fields.TryGetValue(field.Key, out var json))
                {
                    continue;
                }

                try
                {
                    field.Field.SetValue(window, JsonSerializer.Deserialize(json, field.Field.FieldType, options));
                }
                catch (Exception error)
                {
                    EditorReports.Warn(
                        $"Acacia editor window '{state.Id}' field {field.Key} was not restored: {error.Message}");
                }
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
                        AssemblyName.ReferenceMatchesDefinition(reference, candidate.GetName()));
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

    /// <summary>A window open when its session stopped, with its kept fields as JSON.</summary>
    internal sealed record EditorWindowState(
        string Id,
        string DeclarationId,
        string TypeName,
        IReadOnlyDictionary<string, string> Fields);
}
