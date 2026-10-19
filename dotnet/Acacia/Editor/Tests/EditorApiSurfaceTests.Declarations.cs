using System.Reflection;
using Acacia.Editor.Build;
using Acacia.Editor.Windows;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void StartupSession_DeclaresMenuItemsAndHooksFromTheGeneratedTable()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(DeclaredMenuItems).Assembly.Location });
        session.Invoke(() =>
        {
            var commandId = "menu:" + DeclaredMenuItems.Path;
            Assert.Contains(
                new CommandDeclaration(commandId, "Declared Item", "Tests", string.Empty),
                session.Declarations.Commands);
            Assert.Contains(
                new MenuItemDeclaration(DeclaredMenuItems.Path, commandId, 7),
                session.Declarations.MenuItems);
            Assert.Contains(
                new EditorHookDeclaration("codeInitializing", typeof(DeclaredMenuItems).FullName!, "Initialize", 0),
                session.Declarations.Hooks);

            // The session runs its own copy of this assembly; the build
            // processor the fixture plugin registers is the way to reach it.
            var loaded = BuildPipeline.GetRegisteredProcessors()
                .Single(type => type.FullName == typeof(SampleBuildProcessor).FullName).Assembly;
            var runs = loaded.GetType(typeof(DeclaredMenuItems).FullName!)!
                .GetProperty(nameof(DeclaredMenuItems.Runs), BindingFlags.Public | BindingFlags.Static)!;
            Assert.Equal(0, runs.GetValue(null));
            EditorCommands.Execute(commandId);
            Assert.Equal(1, runs.GetValue(null));
        });
    }
}

public static class DeclaredMenuItems
{
    public const string Path = "Tests/Declared Item";

    public static int Runs { get; private set; }

    [MenuItem(Path, Order = 7)]
    private static void Run() => Runs++;

    [OnCodeInitializing]
    private static void Initialize()
    {
    }
}
