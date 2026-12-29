using Acacia.Editor.Tilemap;
using Acacia.Engine.UI;

namespace Acacia.Editor.Tilemap2D;

internal sealed class Tilemap2DPaletteSection : ITilemapPaletteTransformSection
{
    public string Dimension => "2d";
    public string ContainerId => "transform-2d";

    public void Bind(EditorGui content)
    {
        content.OnAction("flip-horizontal", action =>
        {
            if (action.EventType == "click")
                Tilemap2DTransform.Current.FlipHorizontal = !Tilemap2DTransform.Current.FlipHorizontal;
        });
        content.OnAction("flip-vertical", action =>
        {
            if (action.EventType == "click")
                Tilemap2DTransform.Current.FlipVertical = !Tilemap2DTransform.Current.FlipVertical;
        });
        content.OnAction("flip-diagonal", action =>
        {
            if (action.EventType == "click")
                Tilemap2DTransform.Current.FlipDiagonal = !Tilemap2DTransform.Current.FlipDiagonal;
        });
        content.OnAction("tint-index", action =>
        {
            if (
                action is InputEvent { Value: UIValue.Number number }
                && double.IsFinite(number.Value)
                && number.Value is >= 0 and <= byte.MaxValue
            )
                Tilemap2DTransform.Current.Tint = (byte)number.Value;
        });
    }

    public void Refresh(EditorDocument document)
    {
        var transform = Tilemap2DTransform.Current;
        if (document.GetElementById("flip-horizontal") is { } horizontal)
            horizontal.ClassList.Set("selected", transform.FlipHorizontal);
        if (document.GetElementById("flip-vertical") is { } vertical)
            vertical.ClassList.Set("selected", transform.FlipVertical);
        if (document.GetElementById("flip-diagonal") is { } diagonal)
            diagonal.ClassList.Set("selected", transform.FlipDiagonal);
        if (document.GetElementById("tint-index") is { } tint)
            tint.SetValueAsNumber(transform.Tint);
    }
}
