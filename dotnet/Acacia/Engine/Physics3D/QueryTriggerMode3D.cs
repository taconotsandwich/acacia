namespace Acacia.Engine.Physics3D;

/// <summary>Controls whether 3D physics queries include trigger colliders.</summary>
public enum QueryTriggerMode3D : byte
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
