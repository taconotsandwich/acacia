#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>Variant discriminator for <see cref="ObstacleShape3D"/>.</summary>
public enum ObstacleShape3DKind : byte
{
    Box = 0,
    Cylinder = 1,
}
