#nullable enable

using System.ComponentModel;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.CompilerServices;

/// <summary>One configuration field of a task type. Emitted by the <c>LeafBindingGenerator</c>.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class BehaviorTaskField
{
    private readonly string[]? _enumMembers;
    private readonly Func<AssetId, bool>? _assetResolves;

    private BehaviorTaskField(
        string name,
        BehaviorTaskFieldKind kind,
        bool required,
        BehaviorTaskValue? defaultValue,
        string[]? enumMembers = null,
        Func<AssetId, bool>? assetResolves = null
    )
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

    internal BehaviorTaskFieldKind Kind { get; }

    internal bool Required { get; }

    /// <summary>
    /// The value an optional field reads as when the node has none; null for a null string or an empty asset.
    /// </summary>
    internal BehaviorTaskValue? DefaultValue { get; }

    /// <summary>Declares a bool field.</summary>
    public static BehaviorTaskField Bool(string name, bool required, bool defaultValue = false) =>
        new(name, BehaviorTaskFieldKind.Bool, required, BehaviorTaskValue.Bool(defaultValue));

    /// <summary>Declares an int field.</summary>
    public static BehaviorTaskField Int(string name, bool required, int defaultValue = 0) =>
        new(name, BehaviorTaskFieldKind.Int, required, BehaviorTaskValue.Int(defaultValue));

    /// <summary>Declares a float field.</summary>
    public static BehaviorTaskField Float(string name, bool required, float defaultValue = 0f) =>
        new(name, BehaviorTaskFieldKind.Float, required, BehaviorTaskValue.Float(defaultValue));

    /// <summary>Declares a string field.</summary>
    public static BehaviorTaskField String(string name, bool required, string? defaultValue = null) =>
        new(
            name,
            BehaviorTaskFieldKind.String,
            required,
            defaultValue is null ? null : BehaviorTaskValue.String(defaultValue)
        );

    /// <summary>Declares an enum field by its member names.</summary>
    public static BehaviorTaskField Choice(string name, bool required, string[] members, string? defaultValue = null)
    {
        ArgumentNullException.ThrowIfNull(members);
        return new(
            name,
            BehaviorTaskFieldKind.Choice,
            required,
            defaultValue is null ? null : BehaviorTaskValue.Choice(defaultValue),
            enumMembers: members
        );
    }

    /// <summary>
    /// Declares an asset reference field. An optional field reads as the empty reference when the node has none.
    /// </summary>
    public static BehaviorTaskField AssetRef<T>(string name, bool required)
        where T : Asset =>
        new(name, BehaviorTaskFieldKind.AssetRef, required, defaultValue: null, assetResolves: static id =>
            DataBridge.GetCached(id) is T || Assets.IsCompatible(new AssetRef<T>(id))
        );

    /// <summary>Declares a typed identifier field.</summary>
    public static BehaviorTaskField Identifier(string name, bool required, uint defaultValue = 0) =>
        new(name, BehaviorTaskFieldKind.Identifier, required, BehaviorTaskValue.Identifier(defaultValue));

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
            problems.Add(
                Problem(
                    BehaviorBindingProblemKind.IncompatibleValue,
                    leaf,
                    $"expects {Kind} but the graph carries {value.Kind}."
                )
            );
        }
        else if (Kind == BehaviorTaskFieldKind.Choice && Array.IndexOf(_enumMembers!, value.AsText) < 0)
        {
            problems.Add(
                Problem(BehaviorBindingProblemKind.IncompatibleValue, leaf, $"has no member '{value.AsText}'.")
            );
        }
        else if (Kind == BehaviorTaskFieldKind.AssetRef)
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
                problems.Add(
                    Problem(BehaviorBindingProblemKind.MissingRequiredValue, leaf, "has an empty asset reference.")
                );
            }

            return;
        }

        string? reason = null;
        bool resolved;
        try
        {
            resolved = _assetResolves!(asset);
        }
        catch (Exception failure)
            when (failure is InvalidOperationException or DllNotFoundException or EntryPointNotFoundException)
        {
            resolved = false;
            reason = failure.Message;
        }

        if (!resolved)
        {
            problems.Add(
                Problem(
                    BehaviorBindingProblemKind.UnresolvedAsset,
                    leaf,
                    $"references asset '{asset.Value}', which does not resolve to the field's type"
                        + (reason is null ? "." : $": {reason}")
                )
            );
        }
    }

    private BehaviorBindingProblem Problem(BehaviorBindingProblemKind kind, LeafRequirement leaf, string detail) =>
        new(kind, leaf, Name, $"Task type '{leaf.Name}' field '{Name}' {detail}");
}
