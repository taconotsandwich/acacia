#nullable enable

using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

internal readonly struct BehaviorLeafBinding
{
    // Mirrors NATIVE_TASK_PREFIX of acacia-behavior.
    private const string NativeTaskPrefix = "acacia.";

    private BehaviorLeafBinding(
        LeafRequirement requirement,
        Func<bool>? condition = null,
        Func<LayerStatus>? task = null,
        Action? action = null,
        Func<BehaviorTask>? taskFactory = null
    )
    {
        Requirement = requirement;
        Condition = condition;
        Task = task;
        Action = action;
        TaskFactory = taskFactory;
    }

    internal LeafRequirement Requirement { get; }

    internal Func<bool>? Condition { get; }

    internal Func<LayerStatus>? Task { get; }

    internal Action? Action { get; }

    /// <summary>Creates the configured instance for one activation of a typed task leaf.</summary>
    internal Func<BehaviorTask>? TaskFactory { get; }

    internal static BehaviorLeafBinding Bind(
        LeafRequirement requirement,
        LeafTable leaves,
        List<BehaviorBindingProblem> problems
    )
    {
        BehaviorGuards.RequireName(requirement.Name, nameof(requirement));
        BehaviorGuards.RequireLeafKind(requirement.Kind, nameof(requirement));
        if (requirement.Config is { } config)
        {
            // The world binds and runs its own tasks; the empty binding only keeps their leaf index.
            return requirement.Name.StartsWith(NativeTaskPrefix, StringComparison.Ordinal)
                ? new BehaviorLeafBinding(requirement)
                : new BehaviorLeafBinding(requirement, taskFactory: BindTaskType(requirement, config, problems));
        }

        switch (requirement.Kind)
        {
            case LeafKind.Condition when leaves.TryGetCondition(requirement.Name, out Func<bool> condition):
                return new BehaviorLeafBinding(requirement, condition: condition);
            case LeafKind.Task when leaves.TryGetTask(requirement.Name, out Func<LayerStatus> task):
                return new BehaviorLeafBinding(requirement, task: task);
            case LeafKind.Action when leaves.TryGetAction(requirement.Name, out Action action):
                return new BehaviorLeafBinding(requirement, action: action);
            default:
                problems.Add(
                    new BehaviorBindingProblem(
                        BehaviorBindingProblemKind.MissingLeaf,
                        requirement,
                        field: null,
                        $"{requirement.Kind} '{requirement.Name}' is not defined; declare a matching "
                            + "[Condition]/[Task]/[Action] method, or assign a graph that matches this brain."
                    )
                );
                return default;
        }
    }

    private static Func<BehaviorTask>? BindTaskType(
        LeafRequirement requirement,
        BehaviorTaskConfig config,
        List<BehaviorBindingProblem> problems
    )
    {
        if (BehaviorTaskRegistry.TryGet(requirement.Name, out BehaviorTaskType? type))
        {
            return type.Bind(requirement, config, problems);
        }

        problems.Add(
            new BehaviorBindingProblem(
                BehaviorBindingProblemKind.MissingTaskType,
                requirement,
                field: null,
                $"Task type '{requirement.Name}' is not registered."
            )
        );
        return null;
    }
}
