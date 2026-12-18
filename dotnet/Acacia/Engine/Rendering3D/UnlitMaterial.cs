using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Flat-color material with no lighting response. Wraps an entry in the
/// Rust MaterialStore and provides typed access to base color and alpha mode.
/// </summary>
public sealed class UnlitMaterial : Material
{
    /// <summary>Wrap an existing material by its lo/hi UUID halves.</summary>
    internal UnlitMaterial(ulong idLo, ulong idHi)
        : base(idLo, idHi) { }

    /// <summary>Create a new unlit material with default white color.</summary>
    public UnlitMaterial()
        : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(NativeMethods.acacia_material_create_unlit(IdLo, IdHi, 1f, 1f, 1f, 1f));
    }

    /// <summary>Create a new unlit material with the given base color.</summary>
    public UnlitMaterial(Color baseColor)
        : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(
            NativeMethods.acacia_material_create_unlit(IdLo, IdHi, baseColor.R, baseColor.G, baseColor.B, baseColor.A)
        );
    }

    private UnlitMaterial((ulong lo, ulong hi) id)
        : base(id.lo, id.hi) { }
}
