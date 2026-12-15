using Acacia.Editor.Inspection;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Records each field it draws in AppDomain data, which the session's own
/// copy of this assembly shares with the tests, with how many GUIs this
/// drawer built.
/// </summary>
[CustomFieldDrawer(typeof(SliderTestAttribute))]
public sealed class SliderTestDrawer : FieldDrawer
{
    public const string CallsKey = "acacia.tests.field-drawer";

    private int built;

    public override void CreateFieldGUI(EditorGui gui, FieldHandle field)
    {
        built++;
        var step = field.HasArgument("Step") ? $"step {field.Argument<float>("Step")}" : "no step";
        (AppDomain.CurrentDomain.GetData(CallsKey) as List<string>)?.Add(
            $"{field.Node.Value} {field.Component.StableId} {field.Path.Value} '{field.DisplayName}' "
                + $"max {field.Argument<float>("max")} {step}, build {built}"
        );
        gui.Load("Editor/Slider.html");
    }
}
