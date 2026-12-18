#nullable enable

namespace Acacia.Engine.Physics2D;

/// <summary>Controls whether 2D physics queries include trigger colliders.</summary>
public enum QueryTriggerMode2D : byte
{
    /// <summary>Use the global physics setting.</summary>
    UseGlobal = 0,

    /// <summary>Ignore trigger colliders.</summary>
    Ignore = 1,

    /// <summary>Include trigger and non-trigger colliders.</summary>
    Collide = 2,

    /// <summary>Hit only trigger colliders.</summary>
    Only = 3,
}
