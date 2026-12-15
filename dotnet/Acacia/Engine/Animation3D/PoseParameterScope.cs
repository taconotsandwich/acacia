#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>How long a parameter written by a task lasts.</summary>
public enum PoseParameterScope
{
    /// <summary>The value stays; the task succeeds once it is written.</summary>
    Persist,

    /// <summary>The value overrides until the task ends, and the task runs until something ends it.</summary>
    WhileRunning,
}
