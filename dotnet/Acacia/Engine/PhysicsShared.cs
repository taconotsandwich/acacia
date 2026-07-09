namespace Acacia.Engine;

/// <summary>Controls whether physics queries include trigger colliders.</summary>
public enum QueryTriggerMode : byte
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

public enum CombineMode : byte
{
    Average = 0,
    Minimum = 1,
    Maximum = 2,
    Multiply = 3,
}
