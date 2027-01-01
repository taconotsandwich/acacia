using Acacia.Editor;
using Acacia.Editor.Windows;

public static class WindowFixture
{
    internal static void Log(string message) => System.IO.File.AppendAllText(MARKER, "GENERATION:" + message + "\n");

    [OnCodeInitializing]
    private static void Initialize()
    {
        EditorCommandRegistry.Register(new CommandDescriptor("open", "Open", "Fixture", ""), _ => EditorWindows.Open<MainFixtureWindow>());
        EditorCommandRegistry.Register(new CommandDescriptor("close", "Close", "Fixture", ""), _ => FixtureWindow.Main!.Close());
        EditorCommandRegistry.Register(new CommandDescriptor("repaint", "Repaint", "Fixture", ""), _ => FixtureWindow.Main!.Repaint());
        EditorWindows.Open<StartupFixtureWindow>();
    }

    [OnCodeDeinitializing]
    private static void Deinitialize() => Log("deinitialize");
}

public class FixtureWindow(string id) : EditorWindow
{
    internal static FixtureWindow? Main;
    private static bool failed;
    protected override void OnEnable()
    {
        WindowFixture.Log(id + ":enable");
        if (id == "main") Main = this;
        if (id == "self-close") Close();
    }
    protected override void CreateGui(EditorGui gui)
    {
        WindowFixture.Log(id + ":gui");
        if (id == "main") gui.Load("Editor/GENERATION.html");
        if (id == "failure" && !failed)
        {
            failed = true;
            throw new InvalidOperationException("fixture GUI failed");
        }
    }
    protected override void OnDisable() => WindowFixture.Log(id + ":disable");
}

[EditorWindow("main", DisplayName = "GENERATION main", Category = "Fixture", Dock = DockArea.Right)]
public sealed class MainFixtureWindow() : FixtureWindow("main") { }

[EditorWindow("failure", DisplayName = "GENERATION failure", Category = "Fixture", Dock = DockArea.Right)]
public sealed class FailureFixtureWindow() : FixtureWindow("failure") { }

[EditorWindow("self-close", DisplayName = "GENERATION self-close", Category = "Fixture", Dock = DockArea.Right)]
public sealed class SelfCloseFixtureWindow() : FixtureWindow("self-close") { }

[EditorWindow("startup", DisplayName = "GENERATION startup", Category = "Fixture", Dock = DockArea.Right)]
public sealed class StartupFixtureWindow() : FixtureWindow("startup") { }
