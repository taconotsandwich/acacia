namespace Acacia.Engine;

/// <summary>
/// Controls the execution order of a behaviour script, or of an editor hook
/// when placed on the hook method or its class. Lower values run first.
/// </summary>
[AttributeUsage(AttributeTargets.Class | AttributeTargets.Method)]
[NoRustTwin("Rust spells this as the execution_order argument of the script attribute.")]
public sealed class ExecutionOrderAttribute : Attribute
{
    /// <summary>Execution priority value. Lower values run earlier.</summary>
    public int Value { get; }

    /// <summary>Creates an execution order attribute with the specified priority.</summary>
    public ExecutionOrderAttribute(int value) => Value = value;
}
