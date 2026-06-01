#nullable enable
namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A constant background light that applies uniformly to all lit sprites.
///
/// Unlike 3D ambient, this is a per-entity component rather than a global
/// resource, so scenes can have ambient light authored via the node editor
/// alongside other entities. The renderer accumulates all live
/// <c>AmbientLight2D</c> components each frame.
///
/// Corresponds to the Rust <c>AmbientLight2D</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed class AmbientLight2D : Component2D
{
    internal AmbientLight2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>Light color red channel (linear RGB, 0-1).</summary>
    public float ColorR
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorR; } }
        set { unsafe { FfiLight2D data = DefaultAmbient(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorR = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Light color green channel (linear RGB, 0-1).</summary>
    public float ColorG
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorG; } }
        set { unsafe { FfiLight2D data = DefaultAmbient(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorG = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Light color blue channel (linear RGB, 0-1).</summary>
    public float ColorB
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.ColorB; } }
        set { unsafe { FfiLight2D data = DefaultAmbient(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.ColorB = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Linear intensity multiplier.</summary>
    public float Intensity
    {
        get { unsafe { FfiLight2D data; NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); return data.Intensity; } }
        set { unsafe { FfiLight2D data = DefaultAmbient(); NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)); data.Intensity = value; NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)); } }
    }

    private static FfiLight2D DefaultAmbient() => new FfiLight2D
    {
        LightType = Light2DType.Ambient,
        ColorR = 1.0f,
        ColorG = 1.0f,
        ColorB = 1.0f,
        Intensity = 1.0f,
        Radius = 0.0f,
        Falloff = 0.0f,
        DirectionX = 0.0f,
        DirectionY = 0.0f,
        Enabled = 1,
    };
}
