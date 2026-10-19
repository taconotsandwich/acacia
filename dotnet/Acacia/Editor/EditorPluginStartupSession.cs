using System.Reflection;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Engine;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    internal sealed class EditorPluginStartupSession : IDisposable
    {
        private IEditorBridge? bridge = new EditorHostBridge(
            new NativeEditorHost(new CallbackEditorHostTransport(() => startupHostCallback)));
        private readonly EditorPluginContext context = new();
        private readonly List<EditorPlugin> plugins = new();
        private EditorPluginLoadContext? loadContext;

        private EditorPluginStartupSession(EditorPluginPaths paths)
        {
            loadContext = new EditorPluginLoadContext(paths.All);
        }

        public EditorStartupDeclarations Declarations { get; private set; } = null!;

        internal ComponentEditorRegistry ComponentEditors { get; private set; } = null!;

        public static EditorPluginStartupSession Create(EditorPluginPaths paths)
        {
            var session = new EditorPluginStartupSession(paths);
            try
            {
                session.Invoke(() =>
                {
                    BuiltinEditorDeclarations.RegisterDefaults();
                    var load = session.loadContext!.LoadPlugin;
                    var sources = new List<(ComponentEditorLevel Level, Assembly Assembly)>
                    {
                        (ComponentEditorLevel.Engine, typeof(EditorPlugin).Assembly),
                    };
                    sources.AddRange(paths.Packages.Select(path => (ComponentEditorLevel.Package, load(path))));
                    if (paths.Project is not null)
                    {
                        sources.Add((ComponentEditorLevel.Project, load(paths.Project)));
                    }

                    // An assembly listed twice is read once, at its highest level.
                    var assemblies = sources
                        .GroupBy(source => source.Assembly)
                        .Select(group => (Level: group.Max(source => source.Level), Assembly: group.Key))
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

                    foreach (var create in tables.SelectMany(source => source.Table.Plugins))
                    {
                        var plugin = create();
                        session.plugins.Add(plugin);
                        plugin.OnEnable(session.context);
                    }

                    session.ComponentEditors = ComponentEditorRegistry.Create(tables.Select(source => (
                        source.Level,
                        source.Assembly.GetName().Name ?? source.Assembly.FullName ?? string.Empty,
                        source.Table.ComponentEditors)));
                    session.Declarations = CreateDeclarations(
                        assemblies.Select(source => source.Assembly).ToArray(),
                        tables.SelectMany(source => source.Table.Hooks).ToArray(),
                        session.ComponentEditors.Declarations);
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
