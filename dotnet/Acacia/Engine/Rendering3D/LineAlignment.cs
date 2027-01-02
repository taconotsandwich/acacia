#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Controls how the ribbon mesh is oriented relative to the camera.</summary>
public enum LineAlignment : byte
{
    /// <summary>Ribbon always faces the camera (billboard). Default.</summary>
    View = 0,

    /// <summary>Ribbon aligned to the entity's local Z axis.</summary>
    TransformZ = 1,
}
