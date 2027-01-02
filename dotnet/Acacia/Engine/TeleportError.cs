namespace Acacia.Engine;

/// <summary>Why a teleport was refused.</summary>
public enum TeleportError : byte
{
    /// <summary>The host runs without the package of the pose's dimension.</summary>
    DimensionMismatch = 0,
}
