#nullable enable

using System.ComponentModel;
using System.Runtime.Loader;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// A registered task type: what the declaration says, in runtime form. Emitted by the <c>LeafBindingGenerator</c>.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class BehaviorTaskType
{
    private readonly IReadOnlyList<BehaviorTaskField> _fields;
    private readonly Func<BehaviorTaskConfigReader, Func<BehaviorTask>> _bind;

    private BehaviorTaskType(
        string id,
        Type taskType,
        Delegate create,
        BehaviorTaskField[] fields,
        Func<BehaviorTaskConfigReader, Func<BehaviorTask>> bind
    )
    {
        RequireId(id);
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (BehaviorTaskField field in fields)
        {
            if (!names.Add(field.Name))
            {
                throw new ArgumentException($"Task type '{id}' declares field '{field.Name}' twice.", nameof(fields));
            }
        }

        Id = id;
        TaskType = taskType;
        Create = create;
        _fields = fields;
        _bind = bind;
    }

    internal string Id { get; }

    internal Type TaskType { get; }

    private Delegate Create { get; }

    /// <summary>Declares a task type without configuration.</summary>
    public static BehaviorTaskType Of<TTask>(string id, Func<TTask> create)
        where TTask : BehaviorTask
    {
        ArgumentNullException.ThrowIfNull(create);
        return new BehaviorTaskType(id, typeof(TTask), create, Array.Empty<BehaviorTaskField>(), _ => create);
    }

    /// <summary>Declares a task type with typed configuration.</summary>
    public static BehaviorTaskType Of<TTask, TConfig>(
        string id,
        BehaviorTaskField[] fields,
        Func<BehaviorTaskConfigReader, TConfig> decode,
        Func<TTask> create
    )
        where TTask : BehaviorTask<TConfig>
        where TConfig : struct
    {
        ArgumentNullException.ThrowIfNull(fields);
        ArgumentNullException.ThrowIfNull(decode);
        ArgumentNullException.ThrowIfNull(create);
        return new BehaviorTaskType(id, typeof(TTask), create, (BehaviorTaskField[])fields.Clone(), reader =>
        {
            // Decoded once per bind: a config struct is a value, so every activation shares it safely.
            TConfig config = decode(reader);
            return () =>
            {
                TTask task = create();
                task.Configure(config);
                return task;
            };
        });
    }

    /// <summary>
    /// Whether an identifier can name a task type: letters, digits, '_', '.', and '-', not starting with '.' or '-'.
    /// </summary>
    internal static bool IsValidId(string? id)
    {
        if (string.IsNullOrEmpty(id) || id[0] is '.' or '-')
        {
            return false;
        }

        foreach (char ch in id)
        {
            if (!char.IsAsciiLetterOrDigit(ch) && ch is not ('_' or '.' or '-'))
            {
                return false;
            }
        }

        return true;
    }

    internal AssemblyLoadContext? ResolveOwner() => GameplayRegistrationOwner.Resolve(Create);

    /// <summary>Validates a node's configuration, and only then decodes it. Null when it has problems.</summary>
    internal Func<BehaviorTask>? Bind(
        LeafRequirement requirement,
        BehaviorTaskConfig config,
        List<BehaviorBindingProblem> problems
    )
    {
        int before = problems.Count;
        foreach ((string name, _) in config.Values)
        {
            if (!_fields.Any(field => string.Equals(field.Name, name, StringComparison.Ordinal)))
            {
                problems.Add(
                    new BehaviorBindingProblem(
                        BehaviorBindingProblemKind.UnknownField,
                        requirement,
                        name,
                        $"Task type '{Id}' has no field '{name}'."
                    )
                );
            }
        }

        foreach (BehaviorTaskField field in _fields)
        {
            field.Validate(requirement, config, problems);
        }

        return problems.Count == before ? _bind(new BehaviorTaskConfigReader(config, _fields)) : null;
    }

    private static void RequireId(string id)
    {
        if (!IsValidId(id))
        {
            throw new ArgumentException($"'{id}' is not a valid task type identifier.", nameof(id));
        }
    }
}
