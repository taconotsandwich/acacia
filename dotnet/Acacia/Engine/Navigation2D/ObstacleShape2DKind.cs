#nullable enable

namespace Acacia.Engine.Navigation2D;

/// <summary>Variant discriminator for <see cref="ObstacleShape2D"/>.</summary>
public enum ObstacleShape2DKind : byte
{
    Box = 0,
    Circle = 1,
}
