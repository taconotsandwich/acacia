using Acacia.Editor;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Testing;
using EngineClock = Acacia.Engine.Acacia;

public sealed class ManagedEditorCases
{
    public ManagedEditorCases()
    {
        QualificationMarkers.Write("fixture-ran.txt", "constructed");
    }

    [AcaciaTest(Host = TestHost.Editor, Fixture = "tests/fixtures/editor-project", MaxFrames = 20, TimeoutMilliseconds = 120000, Tags = new[] { "managed", "editor" })]
    public async Task EditsAndUndoesThroughTheAuthoringHost(TestContext test)
    {
        Expect.IsFalse(EditorApplication.IsPlaying);
        string project = EditorApplication.Session.ProjectPath;
        var roots = WorldNodes.GetRootNodes();
        Expect.Equal(1, roots.Count);
        var root = roots[0];
        Expect.Equal("Authoring root", root.Name);
        WorldNodes.Rename(root.Node, "Edited through CSharp");
        Expect.IsTrue(EditorUndo.CanUndo);
        await EngineClock.NextFrame();
        Expect.Equal(project, EditorApplication.Session.ProjectPath);
        Expect.Equal("Edited through CSharp", WorldNodes.GetNode(root.Node).Name);
        EditorUndo.Undo();
        Expect.Equal(root.Name, WorldNodes.GetNode(root.Node).Name);
        EditorApplication.SaveAll();
        test.Observe("editor_project", project);
    }

    [AfterEach]
    public async Task Teardown(TestContext test)
    {
        await EngineClock.NextFrame();
        Expect.IsFalse(EditorApplication.IsPlaying);
        Expect.Equal("Authoring root", WorldNodes.GetRootNodes()[0].Name);
        EditorApplication.SaveAll();
        test.Observe("editor_teardown_completed", true);
    }
}


public sealed class ManagedStartupCleanupCases
{
    private bool _editor;

    [AcaciaTest(Host = TestHost.Editor, Fixture = "tests/fixtures/editor-project", MaxFrames = 20, TimeoutMilliseconds = 120000)]
    public async Task RejectsEditorInputDuringStartup(TestContext test)
    {
        _editor = true;
        await RejectInitialCommand(test);
    }

    [AcaciaTest(Host = TestHost.App, MaxFrames = 20, TimeoutMilliseconds = 120000)]
    public async Task RejectsAppInputDuringStartup(TestContext test)
    {
        await RejectInitialCommand(test);
    }

    private async Task RejectInitialCommand(TestContext test)
    {
        if (_editor)
            QualificationMarkers.Write("rejected-editor-copy.txt", EditorApplication.Session.ProjectPath);
        // The authored numeric control reaches host validation in the first
        // managed response, while this body is still awaiting a real frame.
        test.Input.SetGamepadButton(0, uint.MaxValue, true);
        await test.Wait.Frames(5);
        throw new InvalidOperationException("The rejected body must be canceled before resuming.");
    }

    [AfterEach]
    public async Task Teardown()
    {
        await EngineClock.NextFrame();
        if (_editor)
        {
            Expect.IsFalse(EditorApplication.IsPlaying);
            Expect.Equal("Authoring root", WorldNodes.GetRootNodes()[0].Name);
            EditorApplication.SaveAll();
        }
        QualificationMarkers.Write(_editor ? "rejected-editor-cleanup.txt" : "rejected-app-cleanup.txt", "completed");
    }
}
