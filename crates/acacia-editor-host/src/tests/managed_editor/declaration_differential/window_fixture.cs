using Acacia.Editor;
using Acacia.Editor.Windows;

public sealed class WindowFixture : EditorPlugin
{
    internal static void Log(string message) => System.IO.File.AppendAllText(MARKER, "GENERATION:" + message + "\n");
    public override void OnEnable(EditorPluginContext editor)
    {
        foreach (var id in new[] { "main", "failure", "self-close", "startup" })
            editor.Windows.Register(new EditorWindowDescriptor(id, "GENERATION " + id, "Fixture", DockArea.Right), () => new FixtureWindow(id));
        editor.Commands.Register(new CommandDescriptor("open", "Open", "Fixture", ""), _ => EditorWindowRegistry.Open("main"));
        editor.Commands.Register(new CommandDescriptor("close", "Close", "Fixture", ""), _ => FixtureWindow.Main!.Close());
        EditorWindowRegistry.Open("startup");
        FAILURE
    }
    public override void OnDisable(EditorPluginContext editor) => Log("plugin-disable");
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
    public override void CreateGUI()
    {
        WindowFixture.Log(id + ":gui");
        if (id == "failure" && !failed)
        {
            failed = true;
            throw new InvalidOperationException("fixture GUI failed");
        }
    }
    public override void OnDisable() => WindowFixture.Log(id + ":disable");
}
