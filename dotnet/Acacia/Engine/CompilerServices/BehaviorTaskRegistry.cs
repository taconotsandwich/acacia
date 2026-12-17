#nullable enable

using System.ComponentModel;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.Loader;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.CompilerServices;

/// <summary>The task types every graph can use, keyed by their stable identifiers.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class BehaviorTaskRegistry
{
    private static readonly object Gate = new();
    private static readonly Dictionary<string, (BehaviorTaskType Type, AssemblyLoadContext? Owner)> Types = new(
        StringComparer.Ordinal
    );

    /// <summary>Registers a declared task type. Called by the generated module initializer.</summary>
    /// <exception cref="InvalidOperationException">A different task type already holds the identifier.</exception>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void Register(BehaviorTaskType type)
    {
        ArgumentNullException.ThrowIfNull(type);
        AssemblyLoadContext? owner = type.ResolveOwner();
        lock (Gate)
        {
            if (!Types.TryGetValue(type.Id, out (BehaviorTaskType Type, AssemblyLoadContext? Owner) existing))
            {
                Types.Add(type.Id, (type, owner));
            }
            else if (existing.Type.TaskType != type.TaskType)
            {
                throw new InvalidOperationException(
                    $"Task type identifier '{type.Id}' is claimed by both "
                        + $"'{existing.Type.TaskType.FullName}' and '{type.TaskType.FullName}'."
                );
            }
        }
    }

    internal static bool TryGet(string id, [NotNullWhen(true)] out BehaviorTaskType? type)
    {
        lock (Gate)
        {
            if (Types.TryGetValue(id, out (BehaviorTaskType Type, AssemblyLoadContext? Owner) entry))
            {
                type = entry.Type;
                return true;
            }
        }

        type = null;
        return false;
    }

    internal static void ReleaseGameplayAssembly(AssemblyLoadContext context)
    {
        lock (Gate)
        {
            foreach (
                string id in Types
                    .Where(entry => ReferenceEquals(entry.Value.Owner, context))
                    .Select(entry => entry.Key)
                    .ToArray()
            )
            {
                Types.Remove(id);
            }
        }
    }
}
