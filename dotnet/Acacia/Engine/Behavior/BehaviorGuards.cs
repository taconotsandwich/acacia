#nullable enable

using System.Collections.ObjectModel;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

internal static class BehaviorGuards
{
    internal static void RequireName(string? value, string name)
    {
        if (value is null)
            throw new ArgumentNullException(name);
        if (string.IsNullOrWhiteSpace(value))
            throw new ArgumentException($"{name} must not be empty.", name);
    }

    internal static void RequireOptionalName(string? value, string name)
    {
        if (value is not null)
            RequireName(value, name);
    }

    internal static void RequireLayerStatus(LayerStatus value, string name) =>
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireLayerStatus(LayerStatus? value, string name)
    {
        if (value is { } status)
            RequireLayerStatus(status, name);
    }

    internal static void RequireRootCompletion(RootCompletion value, string name) =>
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireClock(BehaviorClock clock, uint tickInterval, PausePolicy pausePolicy)
    {
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(clock, nameof(clock));
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(pausePolicy, nameof(pausePolicy));
        if (tickInterval == 0 || (clock == BehaviorClock.Manual && tickInterval != 1))
            throw new ArgumentOutOfRangeException(
                nameof(tickInterval),
                tickInterval,
                $"The {clock} clock cannot tick every {tickInterval} steps."
            );
    }

    internal static void RequireBindableTarget(TaskTarget target, string name)
    {
        if (target == default)
            throw new ArgumentException("The default target always means the behavior's owner.", name);
    }

    internal static void RequireParallelPolicy(ParallelPolicy value, string name) =>
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireAbortPolicy(AbortPolicy value, string name) =>
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireRegionKind(RegionKind value, string name) =>
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireBtNodeKind(BtNodeKind value, string name) =>
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(value, name);

    internal static void RequireLeafKind(LeafKind value, string name) =>
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(value, name);

    internal static float RequireDuration(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static float RequireDeltaTime(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static IReadOnlyList<T> CopyList<T>(IReadOnlyList<T>? values, string name)
        where T : class
    {
        if (values is null || values.Count == 0)
            return Array.Empty<T>();

        var copy = new T[values.Count];
        for (var i = 0; i < values.Count; i++)
        {
            copy[i] = values[i] ?? throw new ArgumentException($"{name} must not contain null entries.", name);
        }

        return new ReadOnlyCollection<T>(copy);
    }

    internal static IReadOnlyList<string> CopyNameList(IReadOnlyList<string>? values, string name)
    {
        if (values is null || values.Count == 0)
            return Array.Empty<string>();

        var copy = new string[values.Count];
        for (var i = 0; i < values.Count; i++)
        {
            string value = values[i];
            RequireName(value, $"{name}[{i}]");
            copy[i] = value;
        }

        return new ReadOnlyCollection<string>(copy);
    }
}
