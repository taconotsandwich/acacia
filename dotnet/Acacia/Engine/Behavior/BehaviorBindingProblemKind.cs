#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Identifies why a graph's leaf could not be bound.</summary>
internal enum BehaviorBindingProblemKind
{
    /// <summary>A condition, task, or action method the graph names is not defined by the owner.</summary>
    MissingLeaf,

    /// <summary>A typed task node names a task type no package registered.</summary>
    MissingTaskType,

    /// <summary>A required configuration field has no value.</summary>
    MissingRequiredValue,

    /// <summary>A configuration value does not have the field's kind, or names no member of its enum.</summary>
    IncompatibleValue,

    /// <summary>A configuration value names a field the task type does not declare.</summary>
    UnknownField,

    /// <summary>A configuration value references an asset that does not resolve to the field's type.</summary>
    UnresolvedAsset,
}
