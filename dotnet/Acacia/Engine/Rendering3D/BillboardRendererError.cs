#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Why a value of a <see cref="BillboardRenderer"/> was refused.</summary>
public enum BillboardRendererError : byte
{
    /// <summary>A side of the size is not finite, or negative.</summary>
    InvalidSize = 0,
}
