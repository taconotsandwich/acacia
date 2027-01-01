using System;
using Acacia.Editor;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace AcaciaEditorScriptingBench;

public abstract class BenchGizmoScript : AcaciaScript { }

public static class BenchScriptingPlugin
{
    private static int _eventCount;
    private static bool _actionEnabled;

    [OnCodeInitializing]
    public static void Initialize()
    {
        EditorEvents.PlayModeChanged += OnPlayModeChanged;
    }

    private static void OnPlayModeChanged(PlayModeState state) => _eventCount++;

    [MenuItem("Bench/Action")]
    public static void RunAction() => _actionEnabled = _eventCount < 0;

    [MenuItem("Bench/Action", Validate = true)]
    public static bool ValidateAction() => _actionEnabled;

    [MenuItem("Bench/Open Panel")]
    public static void OpenPanel() => EditorWindows.OpenNew<BenchPanelWindow>();

    [DrawGizmo(GizmoType.Selected | GizmoType.NotSelected)]
    public static void DrawBenchGizmo(GizmoTarget<BenchGizmoScript> target, GizmoType type)
    {
        float range = target.Get<float>("range");
        EditorGizmos.DrawWireSphere(target.Position, range);
    }
}

[EditorWindow(
    "bench.panel",
    DisplayName = "Bench Panel",
    Category = "Bench",
    Instances = EditorWindowInstances.Multiple
)]
public sealed class BenchPanelWindow : EditorWindow
{
    public BenchPanelWindow()
    {
        UpdateInterval = TimeSpan.FromSeconds(60);
    }

    protected override void CreateGui(EditorGui gui)
    {
        gui.Load("Editor/bench-panel.html");
    }

    protected override void OnUpdate() { }
}
