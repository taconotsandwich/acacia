#nullable enable
namespace Acacia.Engine;

/// <summary>A point light that emits light in all directions from a single point.</summary>
public sealed class PointLight3D : Component3D
{
    internal PointLight3D(EntityRef entity) { Entity = entity; Transform3D = Transform3D.For(entity.Inner); }

    /// <summary>Light color red channel (linear RGB, 0-1).</summary>
    public float ColorR
    {
        get { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); return data.ColorR; } }
        set { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); data.ColorR = value; NativeMethods.acacia_light_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Light color green channel (linear RGB, 0-1).</summary>
    public float ColorG
    {
        get { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); return data.ColorG; } }
        set { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); data.ColorG = value; NativeMethods.acacia_light_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Light color blue channel (linear RGB, 0-1).</summary>
    public float ColorB
    {
        get { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); return data.ColorB; } }
        set { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); data.ColorB = value; NativeMethods.acacia_light_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Luminous power in lumens.</summary>
    public float Intensity
    {
        get { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); return data.Intensity; } }
        set { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); data.Intensity = value; NativeMethods.acacia_light_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Attenuation cutoff distance.</summary>
    public float Range
    {
        get { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); return data.Range; } }
        set { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); data.Range = value; NativeMethods.acacia_light_set(Entity.Inner, (nint)(&data)); } }
    }

    public override bool Enabled
    {
        get { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); return data.Enabled != 0; } }
        set { unsafe { FfiLight data; NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)); data.Enabled = value ? (byte)1 : (byte)0; NativeMethods.acacia_light_set(Entity.Inner, (nint)(&data)); } }
    }
}
