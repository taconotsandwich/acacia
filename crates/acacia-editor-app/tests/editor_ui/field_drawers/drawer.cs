using Acacia.Editor;
using Acacia.Editor.CompilerServices;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Acacia.Engine.UI;

[assembly: EditorDeclarationTableAttribute(typeof(NativeDrawers))]

public sealed class NativeDrawers : EditorDeclarationSource
{
    public override void Declare(EditorDeclarationTable table)
    {
        table.FieldDrawer("script://Rust/drawer_attributes::RangeSlider", nameof(RangeDrawer), static () => new RangeDrawer());
        table.FieldDrawer("script://Rust/drawer_attributes::Alternate", nameof(LaterDrawer), static () => new LaterDrawer());
    }
}
public sealed class RangeDrawer : FieldDrawer
{
    protected override void CreateGui(EditorGui gui, FieldHandle field)
    {
        if (field.Component.StableId != "script://Rust/drawer_game::Turret" || field.Path.ToString() != "arc" || field.DisplayName != "Arc" || field.Argument<string>("label") != "Arc" || field.HasArgument("snap"))
            throw new InvalidOperationException("Incorrect Rust field or arguments");
        var max = field.Argument<double>("max");
        if (field.GetValue().FloatValue != 0.0) throw new InvalidOperationException("Incorrect Rust field value");
        gui.Load("assets/editor/Turret.html");
        gui.OnAction("turret-fire", action =>
        {
            if (action.EventType != "click") return;
            field.SetValue(PropertyValue.Float(max));
            if (field.GetValue().FloatValue != max) throw new InvalidOperationException("Rust field did not change");
            if (gui.Document.GetElementById("turret-status") is { } status) status.SetTextContent("fired");
        });
    }
}
public sealed class LaterDrawer : FieldDrawer
{
    protected override void CreateGui(EditorGui gui, FieldHandle field) => throw new InvalidOperationException("A later attribute must not win");
}
