#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Whether an execution can still advance.</summary>
public enum ExecutionPhase : byte
{
    /// <summary>The execution is live and ticks evaluate it.</summary>
    Active,

    /// <summary>The execution was stopped; only a reset or graph replacement revives it.</summary>
    Stopped,

    /// <summary>The root completed under <see cref="RootCompletion.Finish"/>.</summary>
    Finished,
}
