#nullable enable

using System.ComponentModel;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.CompilerServices;

/// <summary>Reads a node's validated configuration, with field defaults applied. Used by generated code.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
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
        where T : Asset => Find(name) is { } value ? new AssetRef<T>(new AssetId(value.AsAsset)) : default;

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
