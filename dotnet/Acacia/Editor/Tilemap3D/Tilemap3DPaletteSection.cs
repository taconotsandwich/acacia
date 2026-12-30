using Acacia.Editor.Tilemap;
using Acacia.Engine.Tilemap3D;
using Acacia.Engine.UI;

namespace Acacia.Editor.Tilemap3D;

internal sealed class Tilemap3DPaletteSection : ITilemapPaletteTransformSection
{
    private static readonly CellAxis[] Axes = [CellAxis.PositiveX, CellAxis.PositiveY, CellAxis.PositiveZ];

    public string Dimension => "3d";
    public string ContainerId => "transform-3d";

    public void Bind(EditorGui content)
    {
        foreach (var axis in Axes)
            content.OnAction("floor-" + axis, action =>
            {
                if (action.EventType == "click")
                    Tilemap3DTransform.Current.FloorAxis = axis;
            });
        content.OnAction("floor-level", action =>
        {
            if (
                action is InputEvent { Value: UIValue.Number number }
                && number.Value is >= int.MinValue and < int.MaxValue
            )
                Tilemap3DTransform.Current.FloorLevel = (int)number.Value;
        });
    }

    public void Refresh(EditorDocument document)
    {
        var transform = Tilemap3DTransform.Current;
        if (document.GetElementById("floor-level") is { } floor)
            floor.SetValueAsNumber(transform.FloorLevel);
        foreach (var axis in Axes)
            if (document.GetElementById("floor-" + axis) is { } button)
                button.ClassList.Set("selected", transform.FloorAxis == axis);
    }
}
