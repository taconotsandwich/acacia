using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;

namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    /// <summary>Numeric UI longhand. Lengths use logical pixels; angles use radians.</summary>
    /// <remarks>
    /// Scalar scale captures X and writes both axes. Each UI longhand is one ownership unit,
    /// including axis targets.
    /// </remarks>
    public static TweenTarget<float> UiFloat(EntityRef canvas, UiElementId element, UiPropertyId property) =>
        UiTarget<float>(canvas, element, property);

    /// <summary>Two-axis UI position in logical pixels, or a unitless two-axis scale.</summary>
    public static TweenTarget<Vector2> UiVector2(EntityRef canvas, UiElementId element, UiPropertyId property) =>
        UiTarget<Vector2>(canvas, element, property);

    /// <summary>UI color in linear RGBA, including alpha.</summary>
    public static TweenTarget<Color> UiColor(EntityRef canvas, UiElementId element, UiPropertyId property) =>
        UiTarget<Color>(canvas, element, property);

    public static TweenTarget<T> UiColor<T>(EntityRef canvas, UiElementId element, UiPropertyId property)
        where T : unmanaged
    {
        RequireRgba<T>();
        return UiTarget<T>(canvas, element, property);
    }

    private static TweenTarget<T> UiTarget<T>(EntityRef canvas, UiElementId element, UiPropertyId property)
        where T : unmanaged
    {
        RequireEntityIdentity(canvas);
        if (element.Slot == 0 || element.Generation == 0 || (uint)property == 0)
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "A UI target needs a canvas, element, and longhand identity.");
        return new(new(default, Adapter: new("ui", Entity: canvas.Inner.Bits,
            Slot: element.Slot, Generation: element.Generation, Property: (uint)property)));
    }

    /// <summary>Scalar custom UI material property on an element.</summary>
    public static TweenTarget<float> UiMaterialFloat(EntityRef canvas, UiElementId element, string property) =>
        UiMaterialTarget<float>(canvas, element, property);

    /// <summary>Two-component custom UI material property on an element.</summary>
    public static TweenTarget<Vector2> UiMaterialVector2(EntityRef canvas, UiElementId element, string property) =>
        UiMaterialTarget<Vector2>(canvas, element, property);

    /// <summary>Three-component custom UI material property on an element.</summary>
    public static TweenTarget<Vector3> UiMaterialVector3(EntityRef canvas, UiElementId element, string property) =>
        UiMaterialTarget<Vector3>(canvas, element, property);

    /// <summary>Four-component custom UI material property on an element.</summary>
    public static TweenTarget<Vector4> UiMaterialVector4(EntityRef canvas, UiElementId element, string property) =>
        UiMaterialTarget<Vector4>(canvas, element, property);

    /// <summary>Custom UI material color property on an element.</summary>
    public static TweenTarget<Color> UiMaterialColor(EntityRef canvas, UiElementId element, string property) =>
        UiMaterialTarget<Color>(canvas, element, property);

    /// <summary>Custom UI material color or HDR RGBA property on an element.</summary>
    public static TweenTarget<T> UiMaterialColor<T>(EntityRef canvas, UiElementId element, string property)
        where T : unmanaged
    {
        RequireRgba<T>();
        return UiMaterialTarget<T>(canvas, element, property);
    }

    private static TweenTarget<T> UiMaterialTarget<T>(EntityRef canvas, UiElementId element, string property)
        where T : unmanaged
    {
        RequireEntityIdentity(canvas);
        if (element.Slot == 0 || element.Generation == 0 || string.IsNullOrWhiteSpace(property))
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "A UI material target needs a canvas, element, and property name.");
        return new(new(default, Adapter: new("ui_material", Entity: canvas.Inner.Bits,
            Slot: element.Slot, Generation: element.Generation, Parameter: property)));
    }
}
