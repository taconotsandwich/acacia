using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Input;
using Acacia.Engine.UI;

[EditorWindow("fixture.presentation-probe", Title = "Probe", Category = "Tools", Dock = DockArea.Right, Instances = EditorWindowInstances.Multiple)]
public sealed class PresentationProbeWindow : EditorWindow
{
    private static readonly UICollectionId Rows = UICollectionId.FromName("rows");

    private static UICollectionKey Key(long value) => new(UICollectionKeyKind.Integer, value, string.Empty);
    private static UICollectionKey Key(string value) => new(UICollectionKeyKind.Text, 0, value);
    private static UICollectionField Label(string value) => new(UICollectionFieldId.FromName("label"), new UIValue.Text(value));
    private static UICollectionRecord Row(UICollectionKey key, string value) => new(key, [Label(value)]);

    protected override void CreateGui(EditorGui gui)
    {
        gui.Load("assets/editor/Probe.html");
        gui.OnAction("probe-apply", action =>
        {
            if (!action.Is(UIEventId.Click)) return;
            var ui = gui.Presentation;
            ui.TryFindElement("probe-note", out var note);
            ui.TryFindElement("probe-gain", out var gain);
            ui.TryFindElement("probe-mute", out var mute);
            ui.TryFindElement("probe-status", out var status);
            var took = ui.TrySetBinding(UIBindingId.FromName("note-width"), new UIValue.Number(137));
            took &= ui.TrySetClass(note, "tall", true);
            took &= ui.TrySetState(note, ui.ResolveState("armed"), true);
            took &= ui.TrySetBinding(UIBindingId.FromName("caption"), new UIValue.Text("managed title"));
            took &= ui.ApplyBindings([new UIBindingWrite(UIBindingId.FromName("detail"), new UIValue.Text("managed detail"))]);
            took &= ui.ReplaceCollection(Rows, [Row(Key(1), "row 1"), Row(Key(2), "row 2"), Row(Key(3), "row 3")]);
            took &= ui.ApplyCollectionDiff(Rows, [
                UICollectionChange.Insert(Row(Key("inserted"), "row inserted"), Key(1)),
                UICollectionChange.Update(Key(2), [Label("row 2 updated")]),
                UICollectionChange.Move(Key(3)),
                UICollectionChange.Remove(Key(1)),
            ]);
            took &= ui.TrySetValue(gain, 0.25);
            took &= ui.TrySetChecked(mute, true);
            took &= ui.TrySetEnabled(mute, false);
            if (took) ui.TrySetText(status, "applied");
        });
        gui.OnAction("probe-restore", action =>
        {
            if (!action.Is(UIEventId.Click)) return;
            var ui = gui.Presentation;
            ui.TryFindElement("probe-note", out var note);
            ui.TryFindElement("probe-gain", out var gain);
            ui.TrySetBinding(UIBindingId.FromName("note-width"), new UIValue.Number(180));
            ui.TrySetClass(note, "tall", false);
            ui.TrySetState(note, ui.ResolveState("armed"), false);
            ui.TrySetVisible(gain, false);
            ui.ApplyCollectionDiff(Rows, [UICollectionChange.Clear()]);
        });
        gui.OnAction("probe-refused", action =>
        {
            if (!action.Is(UIEventId.Click)) return;
            var ui = gui.Presentation;
            ui.TrySetBinding(UIBindingId.FromName("note-width"), new UIValue.Text("not-a-number"));
            ui.ReplaceCollection(Rows, [Row(Key(1), "kept")]);
            ui.ApplyCollectionDiff(Rows, [
                UICollectionChange.Update(Key(1), [Label("lost")]),
                UICollectionChange.Remove(Key(99)),
            ]);
        });
    }
}
