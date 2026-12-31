#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A constant background light that applies uniformly to all lit sprites.
///
/// Unlike 3D ambient, this is a per-entity component rather than a global
/// resource, so worlds can have ambient light authored via the node editor
/// alongside other entities. The renderer accumulates all live
/// <c>AmbientLight</c> components each frame.
///
/// Corresponds to the Rust <c>AmbientLight</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed partial class AmbientLight : Component2D
{
    internal AmbientLight(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    private unsafe FfiAmbientLight ReadData()
    {
        FfiAmbientLight data;
        ThrowIfFailed(NativeMethods.acacia_ambient_light_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiAmbientLight data)
    {
        Light2DException.ThrowIfFailed(
            NativeMethods.acacia_ambient_light_set(Entity, (nint)(&data)),
            "Native AmbientLight call failed"
        );
    }

    /// <summary>Light color, encoded in sRGB; the alpha is ignored.</summary>
    public Color Color
    {
        get
        {
            var data = ReadData();
            return new Color(data.ColorR, data.ColorG, data.ColorB);
        }
        set
        {
            var data = ReadData();
            data.ColorR = value.R;
            data.ColorG = value.G;
            data.ColorB = value.B;
            WriteData(data);
        }
    }

    /// <summary>Linear intensity multiplier.</summary>
    public float Intensity
    {
        get => ReadData().Intensity;
        set
        {
            var data = ReadData();
            data.Intensity = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Sort layers this light affects, stored sorted by ascending index and deduplicated.
    /// An empty list lights every sort layer.
    /// Custom sprite shaders only output colour without the lit normal/layer attachment,
    /// so their pixels count as sort layer 0 and a light targeting only other layers does
    /// not light them.
    /// </summary>
    public unsafe IReadOnlyList<SortLayer> TargetSortLayers
    {
        get
        {
            FfiAmbientLight data = ReadData();
            return Light2DException.ReadTargetSortLayers(data.TargetSortLayers);
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            FfiAmbientLight data = ReadData();
            Light2DException.WriteTargetSortLayers(data.TargetSortLayers, value);
            WriteData(data);
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native AmbientLight call failed", status));
    }
}
