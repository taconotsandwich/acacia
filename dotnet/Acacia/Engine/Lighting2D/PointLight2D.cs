#nullable enable
namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A 2D point light that emits in all directions from a single world-space
/// position. Attenuates over distance according to <see cref="Radius"/> and
/// <see cref="Falloff"/>.
///
/// Corresponds to the Rust <c>PointLight2D</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed class PointLight2D : Component2D
{
    internal PointLight2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>Light color red channel (linear RGB, 0-1).</summary>
    public float ColorR
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorR; } }
        set { unsafe { FfiLight2D data = DefaultPoint(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorR = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Light color green channel (linear RGB, 0-1).</summary>
    public float ColorG
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorG; } }
        set { unsafe { FfiLight2D data = DefaultPoint(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorG = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Light color blue channel (linear RGB, 0-1).</summary>
    public float ColorB
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorB; } }
        set { unsafe { FfiLight2D data = DefaultPoint(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorB = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Linear intensity multiplier.</summary>
    public float Intensity
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.Intensity; } }
        set { unsafe { FfiLight2D data = DefaultPoint(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.Intensity = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Attenuation cutoff distance in world units.</summary>
    public float Radius
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.Radius; } }
        set { unsafe { FfiLight2D data = DefaultPoint(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.Radius = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Falloff exponent: 1.0 = linear, 2.0 = quadratic.</summary>
    public float Falloff
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.Falloff; } }
        set { unsafe { FfiLight2D data = DefaultPoint(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.Falloff = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    private static FfiLight2D DefaultPoint() => new FfiLight2D
    {
        LightType = Light2DType.Point,
        ColorR = 1.0f,
        ColorG = 1.0f,
        ColorB = 1.0f,
        Intensity = 1.0f,
        Radius = 5.0f,
        Falloff = 1.0f,
        DirectionX = 0.0f,
        DirectionY = 0.0f,
        Enabled = 1,
    };
}
