using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Input;
using Acacia.Engine.UI;

[EditorWindow(
    "fixture.presentation-probe",
    DisplayName = "Probe",
    Category = "Tools",
    Dock = DockArea.Right,
    Instances = EditorWindowInstances.Multiple
)]
public sealed class PresentationProbeWindow : EditorWindow
{
    private static readonly UICollectionId Rows = UICollectionId.FromName("rows");

    private static UICollectionKey Key(long value) => new UICollectionKey.Integer(value);
    private static UICollectionKey Key(string value) => new UICollectionKey.Text(value);
    private static UICollectionField Label(string value) =>
        new(UICollectionFieldId.FromName("label"), new UIValue.Text(value));
    private static UICollectionRecord Row(UICollectionKey key, string value) => new(key, [Label(value)]);

    protected override void CreateGui(EditorGui gui)
    {
        gui.Load("assets/editor/Probe.html");
        gui.OnAction("probe-apply", action =>
        {
            if (action.EventType != "click") return;
            var ui = gui.Document;
            var note = ui.GetElementById("probe-note")!;
            var gain = ui.GetElementById("probe-gain")!;
            var mute = ui.GetElementById("probe-mute")!;
            var status = ui.GetElementById("probe-status")!;
            ui.SetBinding(UIBindingId.FromName("note-width"), new UIValue.Number(137));
            note.ClassList.Add("tall");
            note.SetState("armed", true);
            ui.SetBinding(UIBindingId.FromName("caption"), new UIValue.Text("managed title"));
            ui.ApplyBindings([new UIBindingWrite(UIBindingId.FromName("detail"), new UIValue.Text("managed detail"))]);
            ui.ReplaceCollection(Rows, [Row(Key(1), "row 1"), Row(Key(2), "row 2"), Row(Key(3), "row 3")]);
            ui.ApplyCollectionDiff(Rows, [
                UICollectionChange.Insert(Row(Key("inserted"), "row inserted"), Key(1)),
                UICollectionChange.Update(Key(2), [Label("row 2 updated")]),
                UICollectionChange.Move(Key(3)),
                UICollectionChange.Remove(Key(1)),
            ]);
            gain.SetValueAsNumber(0.25);
            mute.SetChecked(true);
            mute.SetDisabled(true);
            status.SetTextContent("applied");
        });
        gui.OnAction("probe-restore", action =>
        {
            if (action.EventType != "click") return;
            var ui = gui.Document;
            var note = ui.GetElementById("probe-note")!;
            var gain = ui.GetElementById("probe-gain")!;
            ui.SetBinding(UIBindingId.FromName("note-width"), new UIValue.Number(180));
            note.ClassList.Remove("tall");
            note.SetState("armed", false);
            gain.SetHidden(true);
            ui.ApplyCollectionDiff(Rows, [UICollectionChange.Clear()]);
        });
        gui.OnAction("probe-refused", action =>
        {
            if (action.EventType != "click") return;
            var ui = gui.Document;
            var status = ui.GetElementById("probe-status")!;
            try
            {
                ui.SetBinding(UIBindingId.FromName("note-width"), new UIValue.Text("not-a-number"));
            }
            catch (UICommandException refused) when (refused.Error == UICommandError.WrongValueKind)
            {
                status.SetTextContent("refused");
            }
            ui.ReplaceCollection(Rows, [Row(Key(1), "kept")]);
            ui.ApplyCollectionDiff(Rows, [
                UICollectionChange.Update(Key(1), [Label("lost")]),
                UICollectionChange.Remove(Key(99)),
            ]);
        });
    }
}
