using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;

namespace Acacia.Engine.Tweening;

public static partial class Tween
{
    /// <summary>Tweens a numeric UI longhand property on a mounted UI element.</summary>
    public static TweenHandle UiFloat(
        EntityRef canvas,
        UiElementId element,
        UiPropertyId property,
        float to,
        double duration,
        TweenSettings? settings = null)
    {
        TweenGuards.RequireFloat(to, nameof(to));
        return To(TweenTargets.UiFloat(canvas, element, property), to, duration, settings);
    }

    /// <summary>Tweens a two-axis UI position in logical pixels or scale property on a mounted UI element.</summary>
    public static TweenHandle UiVector2(
        EntityRef canvas,
        UiElementId element,
        UiPropertyId property,
        Vector2 to,
        double duration,
        TweenSettings? settings = null)
    {
        TweenGuards.RequireVector4(new(to, 0f, 0f), nameof(to));
        return To(TweenTargets.UiVector2(canvas, element, property), to, duration, settings);
    }

    /// <summary>Tweens a UI color property in linear RGBA, including alpha.</summary>
    public static TweenHandle UiColor(
        EntityRef canvas,
        UiElementId element,
        UiPropertyId property,
        Color to,
        double duration,
        TweenSettings? settings = null)
        => To(TweenTargets.UiColor(canvas, element, property), to, duration, settings);

    /// <summary>Tweens a typed UI color property in linear RGBA.</summary>
    public static TweenHandle UiColor<T>(
        EntityRef canvas,
        UiElementId element,
        UiPropertyId property,
        T to,
        double duration,
        TweenSettings? settings = null) where T : unmanaged
        => To(TweenTargets.UiColor<T>(canvas, element, property), to, duration, settings);
}
