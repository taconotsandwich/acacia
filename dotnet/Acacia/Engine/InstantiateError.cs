namespace Acacia.Engine;

/// <summary>Why a prototype was not copied.</summary>
public enum InstantiateError : byte
{
    /// <summary>The prototype is gone.</summary>
    PrototypeDead = 0,

    /// <summary>The prototype, or a node under it, holds a component that cannot be copied.</summary>
    PrototypeNotCloneable = 1,
}
