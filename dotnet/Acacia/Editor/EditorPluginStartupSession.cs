using System.Reflection;
using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    /// <summary>
    /// One load of the editor assemblies. <see cref="Create"/> loads them and
    /// reads their declaration tables without running any of their code, so
    /// the host can validate the declarations first. <see cref="Start"/> runs
    /// the load-side hooks and reopens the windows a previous session had open;
    /// <see cref="Stop"/> runs the unload-side hooks, closes the windows,
    /// captures their fields and unloads the assemblies.
    /// </summary>
    internal sealed class EditorPluginStartupSession : IDisposable
    {
        private readonly NativeEditorHost host;
        private IEditorBridge? bridge;
        private EditorPluginLoadContext? loadContext;
        private EditorHookEntry[] hooks = Array.Empty<EditorHookEntry>();
        private EditorWindowEntry[] windowTypes = Array.Empty<EditorWindowEntry>();
        private EditorMenuValidatorEntry[] validators = Array.Empty<EditorMenuValidatorEntry>();
        private EditorShortcutEntry[] windowShortcuts = Array.Empty<EditorShortcutEntry>();
        private ManagedBuildProcessors buildProcessors = ManagedBuildProcessors.Empty;
        private ManagedAssetPostprocessors assetPostprocessors = ManagedAssetPostprocessors.Empty;
        private Assembly[] assemblies = Array.Empty<Assembly>();
        private bool started;

        private EditorPluginStartupSession(IReadOnlyList<string> pluginPaths)
        {
            host = new NativeEditorHost(new CallbackEditorHostTransport(() => startupHostCallback));
            bridge = new EditorHostBridge(host);
            loadContext = new EditorPluginLoadContext(pluginPaths);
        }

        public EditorStartupDeclarations Declarations { get; private set; } = null!;

        internal ManagedEditorWindowHost Windows => host.Windows;

        internal ManagedEditorEventHost Events => host.Events;

        /// <summary>The <see cref="Acacia.Editor.Build.BuildProcessor"/> subclasses of the loaded code, in the order they run.</summary>
        internal IReadOnlyList<Type> BuildProcessorTypes => buildProcessors.Types;

        /// <summary>The <see cref="AssetPostprocessor"/> subclasses of the loaded code, in the order they run.</summary>
        internal IReadOnlyList<Type> AssetPostprocessorTypes => assetPostprocessors.Types;

        /// <summary>The load context this session unloaded, held weakly, once it has stopped.</summary>
        internal WeakReference? UnloadedContext { get; private set; }

        public static EditorPluginStartupSession Create(IReadOnlyList<string> pluginPaths)
        {
            var session = new EditorPluginStartupSession(pluginPaths);
            try
            {
                session.Invoke(() =>
                {
                    BuiltinEditorDeclarations.RegisterDefaults();
                    var loaded = new List<Assembly> { typeof(EditorDeclarationTable).Assembly };
                    loaded.AddRange(pluginPaths.Select(session.loadContext!.LoadPlugin));
                    session.assemblies = ReferenceOrder(loaded.Distinct().ToArray());
                    var tables = session.assemblies
                        .Select(EditorDeclarationTable.Read)
                        .OfType<EditorDeclarationTable>()
                        .ToArray();
                    foreach (var table in tables)
                    {
                        table.Register();
                    }

                    // Sorted by hook, then [ExecutionOrder]; a stable sort keeps
                    // assembly reference order, then each table's type and
                    // method order, for equal keys.
                    session.hooks = tables
                        .SelectMany(table => table.Hooks)
                        .OrderBy(hook => hook.Hook)
                        .ThenBy(hook => hook.Order)
                        .ToArray();
                    session.windowTypes = tables.SelectMany(table => table.Windows).ToArray();
                    session.validators = tables.SelectMany(table => table.Validators).ToArray();
                    session.windowShortcuts = tables.SelectMany(table => table.WindowShortcuts).ToArray();
                    session.buildProcessors = new ManagedBuildProcessors(tables.SelectMany(table => table.BuildProcessors));
                    session.assetPostprocessors = new ManagedAssetPostprocessors(tables.SelectMany(table => table.AssetPostprocessors));
                    session.Declarations = CreateDeclarations(
                        session.assemblies,
                        session.hooks,
                        session.buildProcessors.Types);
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
        /// captured window fields, <c>[OnCodeInitializing]</c>, then reopen the
        /// windows, which runs their OnEnable and CreateGUI. The shortcuts
        /// limited to a window are bound once the hooks registered the windows.
        /// </summary>
        public void Start(IReadOnlyList<EditorWindowState> previous)
        {
            Invoke(() =>
            {
                started = true;
                RunHooks(EditorHook.CodeLoaded);
                var restored = previous.Select(state => (state.Id, Window: Restore(state))).ToArray();
                RunHooks(EditorHook.CodeInitializing);
                RegisterWindowShortcuts();
                foreach (var (id, window) in restored)
                {
                    try
                    {
                        host.Windows.Reopen(id, window);
                    }
                    catch (Exception error)
                    {
                        EditorReports.Error($"Acacia editor window '{id}' failed to reopen: {error}");
                    }
                }

                Declarations = CreateDeclarations(assemblies, hooks, buildProcessors.Types);
            });
        }

        /// <summary>
        /// Run the unload side of a reload: <c>[OnCodeDeinitializing]</c>,
        /// close the windows (OnDisable), capture their fields, then
        /// <c>[OnCodeUnloading]</c>, and unload the assemblies. Returns the
        /// captured windows for the next session.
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
                        RunHooks(EditorHook.CodeDeinitializing);
                        var closed = host.Windows.CloseAll();
                        if (capture)
                        {
                            captured = closed.Select(entry => Capture(entry.Key, entry.Value)).ToArray();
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

        private EditorWindowState Capture(string id, EditorWindow window)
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

            return new EditorWindowState(id, type.FullName ?? type.Name, fields);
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
        string TypeName,
        IReadOnlyDictionary<string, string> Fields);
}
