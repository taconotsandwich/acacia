#nullable enable
namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A 2D directional light that illuminates the whole scene from a fixed
/// direction, analogous to sunlight. Direction is a normalized 2D vector
/// representing the direction the light travels (not the direction it faces).
///
/// Corresponds to the Rust <c>DirectionalLight2D</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed class DirectionalLight2D : Component2D
{
    internal DirectionalLight2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>Light color red channel (linear RGB, 0-1).</summary>
    public float ColorR
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorR; } }
        set { unsafe { FfiLight2D data = DefaultDirectional(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorR = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Light color green channel (linear RGB, 0-1).</summary>
    public float ColorG
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorG; } }
        set { unsafe { FfiLight2D data = DefaultDirectional(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorG = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Light color blue channel (linear RGB, 0-1).</summary>
    public float ColorB
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorB; } }
        set { unsafe { FfiLight2D data = DefaultDirectional(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorB = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Linear intensity multiplier.</summary>
    public float Intensity
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.Intensity; } }
        set { unsafe { FfiLight2D data = DefaultDirectional(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.Intensity = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>
    /// Normalized direction the light travels (X component).
    /// Default points straight down: (0, -1).
    /// </summary>
    public float DirectionX
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.DirectionX; } }
        set { unsafe { FfiLight2D data = DefaultDirectional(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.DirectionX = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>
    /// Normalized direction the light travels (Y component).
    /// Default points straight down: (0, -1).
    /// </summary>
    public float DirectionY
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.DirectionY; } }
        set { unsafe { FfiLight2D data = DefaultDirectional(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.DirectionY = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    private static FfiLight2D DefaultDirectional() => new FfiLight2D
    {
        LightType = Light2DType.Directional,
        ColorR = 1.0f,
        ColorG = 1.0f,
        ColorB = 1.0f,
        Intensity = 1.0f,
        Radius = 0.0f,
        Falloff = 0.0f,
        DirectionX = 0.0f,
        DirectionY = -1.0f,
        Enabled = 1,
    };
}
