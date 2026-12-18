using System.Numerics;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// How light scatters under the surface of a subsurface material, loaded through
/// the AssetServer from an <c>.acaciadata</c> file with
/// <c>type = "acacia.material.diffusionprofile"</c>. Distances are metres.
/// </summary>
[AssetCatalogType("acacia.material.diffusionprofile")]
public sealed class DiffusionProfileAsset : Asset
{
    private const int ValueCount = 10;

    private readonly AssetServerAssetState _state;

    internal DiffusionProfileAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>How far each of red, green and blue scatters, as a fraction of <see cref="ScatterDistance"/>.</summary>
    public unsafe Vector3 ScatterColor
    {
        get
        {
            float* values = stackalloc float[ValueCount];
            Read(values);
            return new Vector3(values[0], values[1], values[2]);
        }
    }

    /// <summary>The scattering distance of a channel whose <see cref="ScatterColor"/> is 1, in metres.</summary>
    public unsafe float ScatterDistance
    {
        get
        {
            float* values = stackalloc float[ValueCount];
            Read(values);
            return values[3];
        }
    }

    /// <summary>The colour light takes on passing through a thin part of the material.</summary>
    public unsafe Vector3 TransmissionTint
    {
        get
        {
            float* values = stackalloc float[ValueCount];
            Read(values);
            return new Vector3(values[4], values[5], values[6]);
        }
    }

    /// <summary>Index of refraction of the material under the surface.</summary>
    public unsafe float Ior
    {
        get
        {
            float* values = stackalloc float[ValueCount];
            Read(values);
            return values[7];
        }
    }

    /// <summary>
    /// The thinnest and the thickest the material is, in metres, which a thickness map's 0 and 1 stand for.
    /// </summary>
    public unsafe Vector2 ThicknessRange
    {
        get
        {
            float* values = stackalloc float[ValueCount];
            Read(values);
            return new Vector2(values[8], values[9]);
        }
    }

    private unsafe void Read(float* values)
    {
        StatusCode status = NativeMethods.acacia_material_diffusion_profile_values(Handle, (IntPtr)values);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException("DiffusionProfileAsset is not loaded.");
    }
}
