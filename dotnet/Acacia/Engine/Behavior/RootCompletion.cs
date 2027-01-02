#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Determines what an execution does when its root region reaches a terminal status.</summary>
public enum RootCompletion : byte
{
    /// <summary>The execution stays active and the next tick evaluates the root again.</summary>
    Repeat,

    /// <summary>The execution ends its remaining activations and stops evaluating.</summary>
    Finish,
}
