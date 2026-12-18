using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Lit material with a simple shininess control for the initial Acacia render pipeline.
/// </summary>
public sealed class LitMaterial : Material
{
    /// <summary>Wrap an existing lit material by its lo/hi UUID halves.</summary>
    internal LitMaterial(ulong idLo, ulong idHi)
        : base(idLo, idHi) { }

    /// <summary>Create a new lit material with default white color and shininess of 32.</summary>
    public LitMaterial()
        : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(NativeMethods.acacia_material_create_lit(IdLo, IdHi, 1f, 1f, 1f, 1f, 32f));
    }

    /// <summary>Create a new lit material with the given base color and shininess.</summary>
    public LitMaterial(Color baseColor, float shininess = 32f)
        : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(
            NativeMethods.acacia_material_create_lit(
                IdLo,
                IdHi,
                baseColor.R,
                baseColor.G,
                baseColor.B,
                baseColor.A,
                shininess
            )
        );
    }

    private LitMaterial((ulong lo, ulong hi) id)
        : base(id.lo, id.hi) { }

    /// <summary>Blinn-Phong shininess exponent.</summary>
    public float Shininess
    {
        get
        {
            unsafe
            {
                float shininess;
                ThrowIfFailed(NativeMethods.acacia_material_get_shininess(IdLo, IdHi, (nint)(&shininess)));
                return shininess;
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_material_set_shininess(IdLo, IdHi, value));
    }
}
