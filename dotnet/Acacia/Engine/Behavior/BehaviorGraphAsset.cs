#nullable enable

using System.Collections.ObjectModel;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

/// <summary>
/// A behavior graph authored in the editor, plus the metadata an <c>AgentBrain</c> needs to validate
/// it: the brain type it was authored for (<see cref="TargetBrain"/>) and the distinct leaf
/// requirements it references (<see cref="RequiredLeaves"/>).
/// </summary>
/// <remarks>
/// <para>
/// The asset is pure data: graph topology and leaf references are serializable, while the executable
/// logic is bound at runtime through a <see cref="LeafTable"/>. Graphs come from the editor; scripts
/// load them and never build one in code. The asset round-trips to and from a compact binary blob via
/// <see cref="ToRuntimeBytes"/> / <see cref="FromRuntimeBytes"/>.
/// </para>
/// </remarks>
[AssetCatalogType("acacia.behavior.behaviorgraph")]
public sealed class BehaviorGraphAsset : AcaciaDataAsset
{
    /// <summary>The <c>type</c> value used by runtime behavior graph <c>.acaciadata</c> envelopes.</summary>
    public const string AcaciaDataTypeName = "acacia.behavior.behaviorgraph";

    /// <summary>
    /// The <c>.acaciadata</c> field that stores the base64 encoded <see cref="ToRuntimeBytes"/> payload.
    /// </summary>
    public const string AcaciaDataRuntimeBytesBase64Field = "runtime_bytes_base64";

    private string? _targetBrain;
    private BehaviorGraphDescriptor? _descriptor;
    private byte[]? _sourceSection;
    private IReadOnlyList<LeafRequirement> _requiredLeaves = Array.Empty<LeafRequirement>();

    /// <summary>Initializes an empty asset, which the data-asset loader populates.</summary>
    public BehaviorGraphAsset() { }

    /// <summary>Initializes a new asset from an in-memory descriptor.</summary>
    /// <param name="descriptor">The graph descriptor the asset carries.</param>
    /// <param name="targetBrain">The brain type name the graph is authored for, or <see langword="null"/>.</param>
    /// <exception cref="ArgumentNullException"><paramref name="descriptor"/> is <see langword="null"/>.</exception>
    internal BehaviorGraphAsset(BehaviorGraphDescriptor descriptor, string? targetBrain = null)
    {
        Descriptor = descriptor ?? throw new ArgumentNullException(nameof(descriptor));
        TargetBrain = targetBrain;
    }

    /// <summary>Gets or sets the graph descriptor. Setting it recomputes <see cref="RequiredLeaves"/>.</summary>
    internal BehaviorGraphDescriptor? Descriptor
    {
        get => _descriptor;
        set
        {
            if (value is not null)
                BehaviorGraphShapeValidator.Validate(value);
            _descriptor = value;
            _sourceSection = null;
            _requiredLeaves = value is null ? Array.Empty<LeafRequirement>() : CollectRequiredLeaves(value);
        }
    }

    /// <summary>Gets or sets the brain type name this graph is authored for (informational metadata).</summary>
    public string? TargetBrain
    {
        get => _targetBrain;
        set
        {
            BehaviorGuards.RequireOptionalName(value, nameof(value));
            _targetBrain = value;
        }
    }

    /// <summary>
    /// Gets the distinct leaves the descriptor references, including each required kind, in a stable
    /// order. <c>Run</c> targets reference regions rather than leaves and are excluded.
    /// </summary>
    internal IReadOnlyList<LeafRequirement> RequiredLeaves => _requiredLeaves;

    /// <summary>Serializes the descriptor to a compact, versioned binary blob.</summary>
    /// <returns>The encoded bytes.</returns>
    /// <exception cref="InvalidOperationException">The asset has no descriptor.</exception>
    internal byte[] ToRuntimeBytes()
    {
        if (_descriptor is null)
        {
            throw new InvalidOperationException("Behavior graph asset has no descriptor.");
        }

        return BehaviorGraphBinary.Write(_descriptor, _targetBrain, _sourceSection);
    }

#if ACACIA_EDITOR
    /// <summary>Serializes the asset into an authoring-time <c>.acaciadata</c> document.</summary>
    /// <returns>A TOML string with a base64 encoded behavior graph runtime payload.</returns>
    public string ToAcaciaDataToml()
    {
        var bytes = Convert.ToBase64String(ToRuntimeBytes());
        return $"type = \"{AcaciaDataTypeName}\"\n{AcaciaDataRuntimeBytesBase64Field} = \"{bytes}\"";
    }
#endif

    /// <summary>Deserializes an asset previously produced by <see cref="ToRuntimeBytes"/>.</summary>
    /// <param name="bytes">The encoded bytes.</param>
    /// <returns>The reconstructed asset.</returns>
    /// <exception cref="ArgumentNullException"><paramref name="bytes"/> is <see langword="null"/>.</exception>
    /// <exception cref="InvalidDataException">
    /// The blob's magic or version is unrecognized, or it is malformed.
    /// </exception>
    internal static BehaviorGraphAsset FromRuntimeBytes(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        var (descriptor, targetBrain, sourceSection) = BehaviorGraphBinary.Read(bytes);
        return new BehaviorGraphAsset(descriptor, targetBrain) { _sourceSection = sourceSection };
    }

    /// <summary>Deserializes a runtime <c>.acaciadata</c> field map into a behavior graph asset.</summary>
    internal static BehaviorGraphAsset FromAcaciaDataFields(IReadOnlyDictionary<string, object> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        if (!fields.TryGetValue(AcaciaDataRuntimeBytesBase64Field, out var value) || value is not string encoded)
        {
            throw new FormatException(
                $"BehaviorGraphAsset .acaciadata requires a string '{AcaciaDataRuntimeBytesBase64Field}' field."
            );
        }

        return FromRuntimeBytes(Convert.FromBase64String(encoded));
    }

    private static IReadOnlyList<LeafRequirement> CollectRequiredLeaves(BehaviorGraphDescriptor descriptor)
    {
        // Preserve first-seen order for stable, diffable output while de-duplicating.
        var seen = new HashSet<LeafRequirement>();
        var ordered = new List<LeafRequirement>();

        void Add(string? name, LeafKind kind, BehaviorTaskConfig? config = null)
        {
            if (name is not null)
            {
                var requirement = new LeafRequirement(name, kind, config);
                if (seen.Add(requirement))
                {
                    ordered.Add(requirement);
                }
            }
        }

        foreach (var region in descriptor.Regions)
        {
            if (region.Kind == RegionKind.Fsm)
            {
                foreach (var state in region.States)
                {
                    foreach (var action in state.OnEnter)
                    {
                        Add(action, LeafKind.Action);
                    }

                    foreach (var action in state.OnUpdate)
                    {
                        Add(action, LeafKind.Action);
                    }

                    foreach (var action in state.OnExit)
                    {
                        Add(action, LeafKind.Action);
                    }
                }

                foreach (var transition in region.Transitions)
                {
                    Add(transition.Condition, LeafKind.Condition);
                    Add(transition.Guard, LeafKind.Condition);
                }
            }
            else if (region.Root is not null)
            {
                CollectBtLeaves(region.Root, Add);
            }
        }

        return new ReadOnlyCollection<LeafRequirement>(ordered);
    }

    private static void CollectBtLeaves(BtNode node, Action<string?, LeafKind, BehaviorTaskConfig?> add)
    {
        switch (node.Kind)
        {
            case BtNodeKind.Task:
                add(node.LeafName, LeafKind.Task, node.TaskConfig);
                break;
            case BtNodeKind.Condition:
            case BtNodeKind.Guard:
                add(node.LeafName, LeafKind.Condition, null);
                break;
            default:
                break;
        }

        foreach (var child in node.Children)
        {
            CollectBtLeaves(child, add);
        }
    }
}
