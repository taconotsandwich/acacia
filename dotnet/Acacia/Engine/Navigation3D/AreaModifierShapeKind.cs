#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>Variant discriminator for <see cref="AreaModifierShape"/>.</summary>
public enum AreaModifierShapeKind : byte
{
    Box = 0,
    Sphere = 1,
}
