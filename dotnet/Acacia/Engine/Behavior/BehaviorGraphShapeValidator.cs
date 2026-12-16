#nullable enable

using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

/// <summary>Validates descriptor topology and node shape without requiring a bound <see cref="LeafTable"/>.</summary>
internal static class BehaviorGraphShapeValidator
{
    public static void Validate(BehaviorGraphDescriptor descriptor)
    {
        ArgumentNullException.ThrowIfNull(descriptor);

        ValidateName(descriptor.RootRegion, "Root region");

        foreach (var region in descriptor.Regions)
        {
            ValidateRegionShape(descriptor, region);
        }

        ValidateRegionReferenceCycles(descriptor);
    }

    private static void ValidateRegionShape(BehaviorGraphDescriptor descriptor, RegionDescriptor region)
    {
        ValidateName(region.Name, "Region");
        if (!EnumGuards.IsDefined(region.Kind))
        {
            throw new ArgumentException($"Region '{region.Name}' has unknown kind '{region.Kind}'.");
        }

        if (region.Kind == RegionKind.Fsm)
        {
            ValidateFsmShape(descriptor, region);
            return;
        }

        if (region.Root is null)
        {
            throw new ArgumentException($"Behavior-tree region '{region.Name}' has no root node.");
        }

        ValidateBtShape(descriptor, region, region.Root);
    }

    private static void ValidateFsmShape(BehaviorGraphDescriptor descriptor, RegionDescriptor region)
    {
        var stateNames = new HashSet<string>(StringComparer.Ordinal);
        foreach (var state in region.States)
        {
            ValidateName(state.Name, $"State in region '{region.Name}'");
            if (!stateNames.Add(state.Name))
            {
                throw new ArgumentException(
                    $"State '{state.Name}' is declared more than once in region '{region.Name}'."
                );
            }

            ValidateStatus(state.Terminal, $"State '{state.Name}' in region '{region.Name}'");
            ValidateActionNames(region, state.OnEnter);
            ValidateActionNames(region, state.OnUpdate);
            ValidateActionNames(region, state.OnExit);

            if (state.Body is not null)
            {
                ValidateName(state.Body, $"State '{state.Name}' body region");
                if (!descriptor.TryGetRegion(state.Body, out _))
                {
                    throw new ArgumentException(
                        $"State '{state.Name}' in region '{region.Name}' references unknown body region '{state.Body}'."
                    );
                }
            }
        }

        if (stateNames.Count == 0)
        {
            throw new ArgumentException($"FSM region '{region.Name}' has no states.");
        }

        if (region.InitialState is null || !stateNames.Contains(region.InitialState))
        {
            throw new ArgumentException(
                $"FSM region '{region.Name}' has missing or unknown initial state '{region.InitialState}'."
            );
        }

        foreach (var transition in region.Transitions)
        {
            ValidateTransitionShape(region, stateNames, transition);
        }
    }

    private static void ValidateTransitionShape(
        RegionDescriptor region,
        HashSet<string> stateNames,
        TransitionDescriptor transition
    )
    {
        ValidateName(transition.From, $"Transition source in region '{region.Name}'");
        ValidateName(transition.To, $"Transition destination in region '{region.Name}'");
        ValidateSeconds(
            transition.Delay,
            $"Transition '{transition.From}' -> '{transition.To}' in region '{region.Name}'"
        );

        if (!transition.IsAnyState && !stateNames.Contains(transition.From))
        {
            throw new ArgumentException(
                $"Transition in region '{region.Name}' has unknown source state '{transition.From}'."
            );
        }

        if (!stateNames.Contains(transition.To))
        {
            throw new ArgumentException(
                $"Transition in region '{region.Name}' has unknown destination state '{transition.To}'."
            );
        }

        ValidateOptionalLeafName(transition.Condition, $"Transition condition in region '{region.Name}'");
        ValidateOptionalLeafName(transition.Guard, $"Transition guard in region '{region.Name}'");
        ValidateStatus(
            transition.OnStatus,
            $"Transition '{transition.From}' -> '{transition.To}' in region '{region.Name}'"
        );

        if (
            transition.OnStatus is not null
            && (transition.Condition is not null || transition.Guard is not null || transition.Delay != 0f)
        )
        {
            throw new ArgumentException(
                $"Transition '{transition.From}' -> '{transition.To}' in region '{region.Name}' mixes body-status and "
                    + "condition/delay fields."
            );
        }
    }

    private static void ValidateBtShape(BehaviorGraphDescriptor descriptor, RegionDescriptor region, BtNode node)
    {
        if (!EnumGuards.IsDefined(node.Kind))
        {
            throw new ArgumentException($"BT region '{region.Name}' has unknown node kind '{node.Kind}'.");
        }

        if (!EnumGuards.IsDefined(node.ParallelPolicy))
        {
            throw new ArgumentException(
                $"BT region '{region.Name}' has unknown parallel policy '{node.ParallelPolicy}'."
            );
        }

        if (!EnumGuards.IsDefined(node.AbortPolicy))
        {
            throw new ArgumentException($"BT region '{region.Name}' has unknown abort policy '{node.AbortPolicy}'.");
        }

        switch (node.Kind)
        {
            case BtNodeKind.Sequence:
            case BtNodeKind.Selector:
                RequireChildCountAtLeast(region, node, 1);
                RequireNoLeafName(region, node);
                break;
            case BtNodeKind.Parallel:
                RequireChildCountAtLeast(region, node, 1);
                RequireNoLeafName(region, node);
                break;
            case BtNodeKind.Invert:
                RequireChildCount(region, node, 1);
                RequireNoLeafName(region, node);
                break;
            case BtNodeKind.Repeat:
                RequireChildCount(region, node, 1);
                RequireNoLeafName(region, node);
                if (node.RepeatCount < -1 || node.RepeatCount == 0)
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' Repeat count must be -1 or greater than zero."
                    );
                }

                break;
            case BtNodeKind.Cooldown:
            case BtNodeKind.Timeout:
                RequireChildCount(region, node, 1);
                RequireNoLeafName(region, node);
                ValidateSeconds(node.Seconds, $"BT region '{region.Name}' {node.Kind}");
                break;
            case BtNodeKind.Guard:
                RequireChildCount(region, node, 1);
                ValidateName(node.LeafName, $"BT region '{region.Name}' guard condition");
                break;
            case BtNodeKind.Wait:
                RequireChildCount(region, node, 0);
                RequireNoLeafName(region, node);
                ValidateSeconds(node.Seconds, $"BT region '{region.Name}' Wait");
                break;
            case BtNodeKind.Task:
            case BtNodeKind.Condition:
                RequireChildCount(region, node, 0);
                ValidateName(node.LeafName, $"BT region '{region.Name}' {node.Kind} leaf");
                break;
            case BtNodeKind.Run:
                RequireChildCount(region, node, 0);
                ValidateName(node.LeafName, $"BT region '{region.Name}' Run target");
                if (!descriptor.TryGetRegion(node.LeafName!, out _))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' Run references unknown region '{node.LeafName}'."
                    );
                }

                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(node), node.Kind, "Unknown BT node kind.");
        }

        foreach (var child in node.Children)
        {
            ValidateBtShape(descriptor, region, child);
        }
    }

    private static void ValidateRegionReferenceCycles(BehaviorGraphDescriptor descriptor)
    {
        var visiting = new HashSet<string>(StringComparer.Ordinal);
        var visited = new HashSet<string>(StringComparer.Ordinal);

        foreach (var region in descriptor.Regions)
        {
            Visit(region.Name);
        }

        void Visit(string regionName)
        {
            if (visited.Contains(regionName))
            {
                return;
            }

            if (!visiting.Add(regionName))
            {
                throw new ArgumentException(
                    $"Behavior graph contains a region reference cycle involving '{regionName}'."
                );
            }

            if (descriptor.TryGetRegion(regionName, out var region))
            {
                foreach (var reference in CollectRegionReferences(region))
                {
                    Visit(reference);
                }
            }

            visiting.Remove(regionName);
            visited.Add(regionName);
        }
    }

    private static IEnumerable<string> CollectRegionReferences(RegionDescriptor region)
    {
        if (region.Kind == RegionKind.Fsm)
        {
            foreach (var state in region.States)
            {
                if (state.Body is not null)
                {
                    yield return state.Body;
                }
            }

            yield break;
        }

        if (region.Root is not null)
        {
            foreach (var reference in CollectBtRegionReferences(region.Root))
            {
                yield return reference;
            }
        }
    }

    private static IEnumerable<string> CollectBtRegionReferences(BtNode node)
    {
        if (node.Kind == BtNodeKind.Run && node.LeafName is not null)
        {
            yield return node.LeafName;
        }

        foreach (var child in node.Children)
        {
            foreach (var reference in CollectBtRegionReferences(child))
            {
                yield return reference;
            }
        }
    }

    private static void ValidateActionNames(RegionDescriptor region, IReadOnlyList<string> actions)
    {
        foreach (var action in actions)
        {
            ValidateName(action, $"Action in region '{region.Name}'");
        }
    }

    private static void ValidateOptionalLeafName(string? name, string context)
    {
        if (name is not null)
        {
            ValidateName(name, context);
        }
    }

    private static void ValidateName(string? name, string context)
    {
        if (string.IsNullOrWhiteSpace(name))
        {
            throw new ArgumentException($"{context} must not be empty.");
        }
    }

    private static void ValidateStatus(LayerStatus? status, string context)
    {
        if (status is { } value && !EnumGuards.IsDefined(value))
        {
            throw new ArgumentException($"{context} has unknown layer status '{value}'.");
        }
    }

    private static void ValidateSeconds(float seconds, string context)
    {
        if (float.IsNaN(seconds) || float.IsInfinity(seconds) || seconds < 0f)
        {
            throw new ArgumentException($"{context} has invalid duration '{seconds}'.");
        }
    }

    private static void RequireChildCount(RegionDescriptor region, BtNode node, int expected)
    {
        if (node.Children.Count != expected)
        {
            throw new ArgumentException($"BT region '{region.Name}' {node.Kind} requires {expected} child node(s).");
        }
    }

    private static void RequireChildCountAtLeast(RegionDescriptor region, BtNode node, int minimum)
    {
        if (node.Children.Count < minimum)
        {
            throw new ArgumentException(
                $"BT region '{region.Name}' {node.Kind} requires at least {minimum} child node(s)."
            );
        }
    }

    private static void RequireNoLeafName(RegionDescriptor region, BtNode node)
    {
        if (node.LeafName is not null)
        {
            throw new ArgumentException($"BT region '{region.Name}' {node.Kind} must not carry a leaf name.");
        }
    }
}
