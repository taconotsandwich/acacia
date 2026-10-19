using Acacia.Editor;
using Acacia.Editor.Windows;

public static class WindowFixture
{
    internal static void Log(string message) => System.IO.File.AppendAllText(MARKER, "GENERATION:" + message + "\n");

    [OnCodeInitializing]
    private static void Initialize()
    {
        foreach (var id in new[] { "main", "failure", "self-close", "startup" })
            EditorWindowRegistry.Register(new EditorWindowDescriptor(id, "GENERATION " + id, "Fixture", DockArea.Right), () => new FixtureWindow(id));
        EditorCommands.Register(new CommandDescriptor("open", "Open", "Fixture", ""), _ => EditorWindowRegistry.Open("main"));
        EditorCommands.Register(new CommandDescriptor("close", "Close", "Fixture", ""), _ => FixtureWindow.Main!.Close());
        EditorCommands.Register(new CommandDescriptor("repaint", "Repaint", "Fixture", ""), _ => FixtureWindow.Main!.Repaint());
        EditorWindowRegistry.Open("startup");
    }

    [OnCodeDeinitializing]
    private static void Deinitialize() => Log("deinitialize");
}

public sealed class FixtureWindow(string id) : EditorWindow
{
    internal static FixtureWindow? Main;
    private static bool failed;
    public override void OnEnable()
    {
        WindowFixture.Log(id + ":enable");
        if (id == "main") Main = this;
        if (id == "self-close") Close();
    }
    protected override void CreateGUI(EditorGui gui)
    {
        WindowFixture.Log(id + ":gui");
        if (id == "main") gui.Load("Editor/GENERATION.html");
        if (id == "failure" && !failed)
        {
            failed = true;
            throw new InvalidOperationException("fixture GUI failed");
        }
    }
    public override void OnDisable() => WindowFixture.Log(id + ":disable");
}
