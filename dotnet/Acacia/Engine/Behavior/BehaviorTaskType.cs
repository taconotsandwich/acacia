#nullable enable

using System.ComponentModel;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.Loader;

namespace Acacia.Engine.Behavior;

/// <summary>One configuration field of a task type. Emitted by the <c>LeafBindingGenerator</c>.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class BehaviorTaskField
{
    private readonly string[]? _enumMembers;
    private readonly Func<AssetId, bool>? _assetResolves;

    private BehaviorTaskField(
        string name,
        BehaviorTaskValueKind kind,
        bool required,
        BehaviorTaskValue? defaultValue,
        string[]? enumMembers = null,
        Func<AssetId, bool>? assetResolves = null)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        Name = name;
        Kind = kind;
        Required = required;
        DefaultValue = defaultValue;
        _enumMembers = enumMembers;
        _assetResolves = assetResolves;
    }

    internal string Name { get; }

    internal BehaviorTaskValueKind Kind { get; }

    internal bool Required { get; }

    /// <summary>The value an optional field reads as when the node has none; null for a null string or an empty asset.</summary>
    internal BehaviorTaskValue? DefaultValue { get; }

    /// <summary>Declares a bool field.</summary>
    public static BehaviorTaskField Bool(string name, bool required, bool defaultValue = false) =>
        new(name, BehaviorTaskValueKind.Bool, required, BehaviorTaskValue.Bool(defaultValue));

    /// <summary>Declares an int field.</summary>
    public static BehaviorTaskField Int(string name, bool required, int defaultValue = 0) =>
        new(name, BehaviorTaskValueKind.Int, required, BehaviorTaskValue.Int(defaultValue));

    /// <summary>Declares a float field.</summary>
    public static BehaviorTaskField Float(string name, bool required, float defaultValue = 0f) =>
        new(name, BehaviorTaskValueKind.Float, required, BehaviorTaskValue.Float(defaultValue));

    /// <summary>Declares a string field.</summary>
    public static BehaviorTaskField String(string name, bool required, string? defaultValue = null) =>
        new(
            name,
            BehaviorTaskValueKind.String,
            required,
            defaultValue is null ? null : BehaviorTaskValue.String(defaultValue));

    /// <summary>Declares an enum field by its member names.</summary>
    public static BehaviorTaskField Choice(string name, bool required, string[] members, string? defaultValue = null)
    {
        ArgumentNullException.ThrowIfNull(members);
        return new(
            name,
            BehaviorTaskValueKind.Choice,
            required,
            defaultValue is null ? null : BehaviorTaskValue.Choice(defaultValue),
            enumMembers: members);
    }

    /// <summary>Declares an asset reference field. An optional field reads as the empty reference when the node has none.</summary>
    public static BehaviorTaskField AssetRef<T>(string name, bool required)
        where T : Asset =>
        new(
            name,
            BehaviorTaskValueKind.AssetRef,
            required,
            defaultValue: null,
            assetResolves: static id => DataBridge.GetCached(id) is T || Assets.IsCompatible(new AssetRef<T>(id)));

    /// <summary>Declares a typed identifier field.</summary>
    public static BehaviorTaskField Identifier(string name, bool required, uint defaultValue = 0) =>
        new(name, BehaviorTaskValueKind.Identifier, required, BehaviorTaskValue.Identifier(defaultValue));

    internal void Validate(LeafRequirement leaf, BehaviorTaskConfig config, List<BehaviorBindingProblem> problems)
    {
        if (!config.TryGet(Name, out BehaviorTaskValue value))
        {
            if (Required)
            {
                problems.Add(Problem(BehaviorBindingProblemKind.MissingRequiredValue, leaf, "has no value."));
            }

            return;
        }

        if (value.Kind != Kind)
        {
            problems.Add(Problem(
                BehaviorBindingProblemKind.IncompatibleValue,
                leaf,
                $"expects {Kind} but the graph carries {value.Kind}."));
        }
        else if (Kind == BehaviorTaskValueKind.Choice && Array.IndexOf(_enumMembers!, value.AsText) < 0)
        {
            problems.Add(Problem(
                BehaviorBindingProblemKind.IncompatibleValue,
                leaf,
                $"has no member '{value.AsText}'."));
        }
        else if (Kind == BehaviorTaskValueKind.AssetRef)
        {
            ValidateAsset(leaf, new AssetId(value.AsAsset), problems);
        }
    }

    private void ValidateAsset(LeafRequirement leaf, AssetId asset, List<BehaviorBindingProblem> problems)
    {
        if (asset.Value == Guid.Empty)
        {
            if (Required)
            {
                problems.Add(Problem(BehaviorBindingProblemKind.MissingRequiredValue, leaf, "has an empty asset reference."));
            }

            return;
        }

        string? reason = null;
        bool resolved;
        try
        {
            resolved = _assetResolves!(asset);
        }
        catch (Exception failure) when (failure is InvalidOperationException or DllNotFoundException or EntryPointNotFoundException)
        {
            resolved = false;
            reason = failure.Message;
        }

        if (!resolved)
        {
            problems.Add(Problem(
                BehaviorBindingProblemKind.UnresolvedAsset,
                leaf,
                $"references asset '{asset.Value}', which does not resolve to the field's type" +
                (reason is null ? "." : $": {reason}")));
        }
    }

    private BehaviorBindingProblem Problem(BehaviorBindingProblemKind kind, LeafRequirement leaf, string detail) =>
        new(kind, leaf, Name, $"Task type '{leaf.Name}' field '{Name}' {detail}");
}

/// <summary>Reads a node's validated configuration, with field defaults applied. Used by generated code.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public readonly struct BehaviorTaskConfigReader
{
    private readonly BehaviorTaskConfig _config;
    private readonly IReadOnlyList<BehaviorTaskField> _fields;

    internal BehaviorTaskConfigReader(BehaviorTaskConfig config, IReadOnlyList<BehaviorTaskField> fields)
    {
        _config = config;
        _fields = fields;
    }

    /// <summary>Reads a bool field.</summary>
    public bool Bool(string name) => Require(name).AsBool;

    /// <summary>Reads an int field.</summary>
    public int Int(string name) => Require(name).AsInt;

    /// <summary>Reads a float field.</summary>
    public float Float(string name) => Require(name).AsFloat;

    /// <summary>Reads a string field; null only when the field is optional and defaults to null.</summary>
    public string? String(string name) => Find(name)?.AsText;

    /// <summary>Reads an enum field's member name.</summary>
    public string EnumName(string name) => Require(name).AsText;

    /// <summary>Reads an asset reference field; empty only when the field is optional and has no value.</summary>
    public AssetRef<T> AssetRef<T>(string name)
        where T : Asset =>
        Find(name) is { } value ? new AssetRef<T>(new AssetId(value.AsAsset)) : default;

    /// <summary>Reads a typed identifier field.</summary>
    public uint Identifier(string name) => Require(name).AsIdentifier;

    private BehaviorTaskValue Require(string name) =>
        Find(name) ?? throw new InvalidOperationException($"Task configuration field '{name}' has no value.");

    private BehaviorTaskValue? Find(string name)
    {
        if (_config.TryGet(name, out BehaviorTaskValue value))
        {
            return value;
        }

        foreach (BehaviorTaskField field in _fields)
        {
            if (string.Equals(field.Name, name, StringComparison.Ordinal))
            {
                return field.DefaultValue;
            }
        }

        throw new InvalidOperationException($"Task type declares no configuration field '{name}'.");
    }
}

/// <summary>A registered task type: what the declaration says, in runtime form. Emitted by the <c>LeafBindingGenerator</c>.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class BehaviorTaskType
{
    private readonly IReadOnlyList<BehaviorTaskField> _fields;
    private readonly Func<BehaviorTaskConfigReader, Func<BehaviorTask>> _bind;

    private BehaviorTaskType(
        string id,
        Type taskType,
        Delegate create,
        BehaviorTaskField[] fields,
        Func<BehaviorTaskConfigReader, Func<BehaviorTask>> bind)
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
        Func<TTask> create)
        where TTask : BehaviorTask<TConfig>
        where TConfig : struct
    {
        ArgumentNullException.ThrowIfNull(fields);
        ArgumentNullException.ThrowIfNull(decode);
        ArgumentNullException.ThrowIfNull(create);
        return new BehaviorTaskType(
            id,
            typeof(TTask),
            create,
            (BehaviorTaskField[])fields.Clone(),
            reader =>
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

    /// <summary>Whether an identifier can name a task type: letters, digits, '_', '.', and '-', not starting with '.' or '-'.</summary>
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
        List<BehaviorBindingProblem> problems)
    {
        int before = problems.Count;
        foreach ((string name, _) in config.Values)
        {
            if (!_fields.Any(field => string.Equals(field.Name, name, StringComparison.Ordinal)))
            {
                problems.Add(new BehaviorBindingProblem(
                    BehaviorBindingProblemKind.UnknownField,
                    requirement,
                    name,
                    $"Task type '{Id}' has no field '{name}'."));
            }
        }

        foreach (BehaviorTaskField field in _fields)
        {
            field.Validate(requirement, config, problems);
        }

        return problems.Count == before
            ? _bind(new BehaviorTaskConfigReader(config, _fields))
            : null;
    }

    private static void RequireId(string id)
    {
        if (!IsValidId(id))
        {
            throw new ArgumentException($"'{id}' is not a valid task type identifier.", nameof(id));
        }
    }
}

/// <summary>The task types every graph can use, keyed by their stable identifiers.</summary>
public static class BehaviorTaskRegistry
{
    private static readonly object Gate = new();
    private static readonly Dictionary<string, (BehaviorTaskType Type, AssemblyLoadContext? Owner)> Types =
        new(StringComparer.Ordinal);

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
                    $"Task type identifier '{type.Id}' is claimed by both " +
                    $"'{existing.Type.TaskType.FullName}' and '{type.TaskType.FullName}'.");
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
            foreach (string id in Types.Where(entry => ReferenceEquals(entry.Value.Owner, context)).Select(entry => entry.Key).ToArray())
            {
                Types.Remove(id);
            }
        }
    }
}
