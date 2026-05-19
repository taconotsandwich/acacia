namespace Acacia.Engine;

/// <summary>Controls the execution order of a behaviour script. Lower values run first.</summary>
[AttributeUsage(AttributeTargets.Class)]
public sealed class ExecutionOrderAttribute : Attribute
{
    /// <summary>Execution priority value. Lower values run earlier.</summary>
    public int Value { get; }
    /// <summary>Creates an execution order attribute with the specified priority.</summary>
    public ExecutionOrderAttribute(int value) => Value = value;
}
