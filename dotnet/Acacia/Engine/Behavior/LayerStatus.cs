#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>The completion status a region or behavior-tree node reports to its parent layer.</summary>
public enum LayerStatus : byte
{
    /// <summary>The layer is still executing and has not yet completed.</summary>
    Running,

    /// <summary>The layer completed successfully.</summary>
    Success,

    /// <summary>The layer completed unsuccessfully.</summary>
    Failure,
}
