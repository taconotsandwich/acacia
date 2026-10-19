using System.Reflection;
using Acacia.Editor.Authoring;
using Acacia.Engine;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    internal sealed class EditorPluginStartupSession : IDisposable
    {
        private readonly NativeEditorHost host = new(new CallbackEditorHostTransport(() => startupHostCallback));
        private IEditorBridge? bridge;
        private readonly EditorPluginContext context = new();
        private readonly List<EditorPlugin> plugins = new();
        private EditorPluginLoadContext? loadContext;

        private EditorPluginStartupSession(IReadOnlyList<string> pluginPaths)
        {
            bridge = new EditorHostBridge(host);
            loadContext = new EditorPluginLoadContext(pluginPaths);
        }

        public EditorStartupDeclarations Declarations { get; private set; } = null!;

        /// <summary>The overlays this session registered and the instances its open viewports hold.</summary>
        internal ManagedEditorOverlayHost Overlays => host.Overlays;

        public static EditorPluginStartupSession Create(IReadOnlyList<string> pluginPaths)
        {
            var session = new EditorPluginStartupSession(pluginPaths);
            try
            {
                session.Invoke(() =>
                {
                    BuiltinEditorDeclarations.RegisterDefaults();
                    var assemblies = new List<Assembly> { typeof(EditorPlugin).Assembly };
                    assemblies.AddRange(pluginPaths.Select(session.loadContext!.LoadPlugin));
                    var tables = assemblies
                        .Distinct()
                        .Select(EditorDeclarationTable.Read)
                        .OfType<EditorDeclarationTable>()
                        .ToArray();
                    foreach (var table in tables)
                    {
                        table.Register();
                    }

                    foreach (var create in tables.SelectMany(table => table.Plugins))
                    {
                        var plugin = create();
                        session.plugins.Add(plugin);
                        plugin.OnEnable(session.context);
                    }

                    session.Declarations = CreateDeclarations(
                        assemblies,
                        tables.SelectMany(table => table.Hooks).ToArray(),
                        tables.SelectMany(table => table.SettingsPages).ToArray());
                });
                return session;
            }
            catch
            {
                session.Dispose();
                throw;
            }
        }

        internal void Invoke(Action callback)
        {
            ObjectDisposedException.ThrowIf(bridge is null, this);
            using var scope = EditorApi.InstallBridge(bridge);
            using var pluginScope = ScriptRuntime.EnterEditorPluginContext();
            callback();
        }

        public void Dispose()
        {
            if (bridge is null)
            {
                return;
            }

            using var scope = EditorApi.InstallBridge(bridge);
            using var pluginScope = ScriptRuntime.EnterEditorPluginContext();
            bridge = null;
            try
            {
                foreach (var id in Windows.EditorWindowRegistry.GetOpenWindows())
                {
                    try
                    {
                        Windows.EditorWindowRegistry.Close(id);
                    }
                    catch (Exception error)
                    {
                        Console.Error.WriteLine("Acacia editor window shutdown failed: " + error);
                    }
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
                for (var i = plugins.Count - 1; i >= 0; i--)
                {
                    try
                    {
                        plugins[i].OnDisable(context);
                    }
                    catch (Exception error)
                    {
                        Console.Error.WriteLine("Acacia editor plugin shutdown failed: " + error);
                    }
                }
            }
            finally
            {
                plugins.Clear();
                loadContext?.Unload();
                loadContext = null;
            }
        }
    }
}
