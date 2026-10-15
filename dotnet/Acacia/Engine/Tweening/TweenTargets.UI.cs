using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;

namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    /// <summary>Numeric UI longhand. Lengths use logical pixels; angles use radians.</summary>
    /// <remarks>Scalar scale captures X and writes both axes. Each UI longhand is one ownership unit, including axis targets.</remarks>
    public static TweenTarget<float> UiFloat(EntityRef canvas, UiElementId element, UiPropertyId property) =>
        UiTarget<float>(canvas, element, property);

    /// <summary>Two-axis UI position in logical pixels, or a unitless two-axis scale.</summary>
    public static TweenTarget<Vector2> UiVector2(EntityRef canvas, UiElementId element, UiPropertyId property) =>
        UiTarget<Vector2>(canvas, element, property);

    /// <summary>UI color in linear RGBA, including alpha.</summary>
    public static TweenTarget<Color> UiColor(EntityRef canvas, UiElementId element, UiPropertyId property) =>
        UiTarget<Color>(canvas, element, property);

    public static TweenTarget<T> UiColor<T>(EntityRef canvas, UiElementId element, UiPropertyId property) where T : unmanaged
    {
        RequireRgba<T>();
        return UiTarget<T>(canvas, element, property);
    }

    private static TweenTarget<T> UiTarget<T>(EntityRef canvas, UiElementId element, UiPropertyId property) where T : unmanaged
    {
        RequireEntityIdentity(canvas);
        if (element.Slot == 0 || element.Generation == 0 || (uint)property == 0)
            throw TweenErrors.Create(TweenError.MissingBinding, "A UI target needs a canvas, element, and longhand identity.");
        return new(new(default, Adapter: new("ui", Entity: canvas.Inner.Bits,
            Slot: element.Slot, Generation: element.Generation, Property: (uint)property)));
    }
}
