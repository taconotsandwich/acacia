using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;

[EditorWindow("fixture.presentation-probe", Title = "Probe", Category = "Tools", Dock = DockArea.Right, Instances = EditorWindowInstances.Multiple)]
public sealed class PresentationProbeWindow : EditorWindow
{
    private static readonly UiCollectionId Rows = UiCollectionId.From("rows");

    private static UiCollectionKey Key(long value) => new(UiCollectionKeyKind.Integer, value, string.Empty);
    private static UiCollectionKey Key(string value) => new(UiCollectionKeyKind.Text, 0, value);
    private static UiCollectionField Label(string value) => new(UiCollectionFieldId.From("label"), new UiValue.Text(value));
    private static UiCollectionRecord Row(UiCollectionKey key, string value) => new(key, [Label(value)]);

    protected override void CreateGUI(EditorGui gui)
    {
        gui.Load("assets/editor/Probe.html");
        gui.OnAction("probe-apply", action =>
        {
            if (!action.Is(UiEventId.Click)) return;
            var ui = gui.Presentation;
            ui.TryFindElement("probe-note", out var note);
            ui.TryFindElement("probe-gain", out var gain);
            ui.TryFindElement("probe-mute", out var mute);
            ui.TryFindElement("probe-status", out var status);
            var took = ui.TrySetBinding(UiBindingId.From("note-width"), new UiValue.Number(137));
            took &= ui.TrySetClass(note, "tall", true);
            took &= ui.TrySetState(note, ui.ResolveState("armed"), true);
            took &= ui.TrySetBinding(UiBindingId.From("caption"), new UiValue.Text("managed title"));
            took &= ui.ApplyBindings([new UiBindingWrite(UiBindingId.From("detail"), new UiValue.Text("managed detail"))]);
            took &= ui.ReplaceCollection(Rows, [Row(Key(1), "row 1"), Row(Key(2), "row 2"), Row(Key(3), "row 3")]);
            took &= ui.ApplyCollectionDiff(Rows, [
                UiCollectionChange.Insert(Row(Key("inserted"), "row inserted"), Key(1)),
                UiCollectionChange.Update(Key(2), [Label("row 2 updated")]),
                UiCollectionChange.Move(Key(3)),
                UiCollectionChange.Remove(Key(1)),
            ]);
            took &= ui.TrySetValue(gain, 0.25);
            took &= ui.TrySetChecked(mute, true);
            took &= ui.TrySetEnabled(mute, false);
            if (took) ui.TrySetText(status, "applied");
        });
        gui.OnAction("probe-restore", action =>
        {
            if (!action.Is(UiEventId.Click)) return;
            var ui = gui.Presentation;
            ui.TryFindElement("probe-note", out var note);
            ui.TryFindElement("probe-gain", out var gain);
            ui.TrySetBinding(UiBindingId.From("note-width"), new UiValue.Number(180));
            ui.TrySetClass(note, "tall", false);
            ui.TrySetState(note, ui.ResolveState("armed"), false);
            ui.TrySetVisible(gain, false);
            ui.ApplyCollectionDiff(Rows, [UiCollectionChange.Clear()]);
        });
        gui.OnAction("probe-refused", action =>
        {
            if (!action.Is(UiEventId.Click)) return;
            var ui = gui.Presentation;
            ui.TrySetBinding(UiBindingId.From("note-width"), new UiValue.Text("not-a-number"));
            ui.ReplaceCollection(Rows, [Row(Key(1), "kept")]);
            ui.ApplyCollectionDiff(Rows, [
                UiCollectionChange.Update(Key(1), [Label("lost")]),
                UiCollectionChange.Remove(Key(99)),
            ]);
        });
    }
}
