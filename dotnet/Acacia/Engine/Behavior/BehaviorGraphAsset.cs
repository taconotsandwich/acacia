
#nullable enable

using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.IO;
using System.Text;

namespace Acacia.Engine.Behavior;

/// <summary>
/// A data asset carrying a behavior-graph <see cref="BehaviorGraphDescriptor"/> plus the metadata an
/// <c>AgentBrain</c> needs to validate it: the brain type it was authored for (<see cref="TargetBrain"/>)
/// and the distinct leaf requirements it references (<see cref="RequiredLeaves"/>).
/// </summary>
/// <remarks>
/// <para>
/// The asset is pure data: graph topology and leaf references are serializable, while the executable
/// logic is bound at runtime through a <see cref="LeafTable"/>. Mirroring <c>AnimationGraphAsset</c>,
/// it round-trips to and from a compact binary blob via <see cref="ToRuntimeBytes"/> /
/// <see cref="FromRuntimeBytes"/>, and provides an in-memory constructor for code and tests.
/// </para>
/// </remarks>
public sealed class BehaviorGraphAsset : AcaciaData
{
    /// <summary>The <c>type</c> value used by runtime behavior graph <c>.acaciadata</c> envelopes.</summary>
    public const string AcaciaDataTypeName = "BehaviorGraphAsset";

    /// <summary>
    /// The <c>.acaciadata</c> field that stores the base64 encoded <see cref="ToRuntimeBytes"/> payload.
    /// </summary>
    public const string AcaciaDataRuntimeBytesBase64Field = "runtime_bytes_base64";

    private string? _targetBrain;
    private BehaviorGraphDescriptor? _descriptor;
    private IReadOnlyList<LeafRequirement> _requiredLeaves = Array.Empty<LeafRequirement>();

    /// <summary>Initializes an empty asset (populated by the data-asset loader or by a setter).</summary>
    public BehaviorGraphAsset()
    {
    }

    /// <summary>Initializes a new asset from an in-memory descriptor.</summary>
    /// <param name="descriptor">The graph descriptor the asset carries.</param>
    /// <param name="targetBrain">The brain type name the graph is authored for, or <see langword="null"/>.</param>
    /// <exception cref="ArgumentNullException"><paramref name="descriptor"/> is <see langword="null"/>.</exception>
    public BehaviorGraphAsset(BehaviorGraphDescriptor descriptor, string? targetBrain = null)
    {
        Descriptor = descriptor ?? throw new ArgumentNullException(nameof(descriptor));
        TargetBrain = targetBrain;
    }

    /// <summary>Gets or sets the graph descriptor. Setting it recomputes <see cref="RequiredLeaves"/>.</summary>
    public BehaviorGraphDescriptor? Descriptor
    {
        get => _descriptor;
        set
        {
            if (value is not null)
                BehaviorGraphShapeValidator.Validate(value);
            _descriptor = value;
            _requiredLeaves = value is null
                ? Array.Empty<LeafRequirement>()
                : CollectRequiredLeaves(value);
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
    public IReadOnlyList<LeafRequirement> RequiredLeaves => _requiredLeaves;

    /// <summary>Serializes the descriptor to a compact, versioned binary blob.</summary>
    /// <returns>The encoded bytes.</returns>
    /// <exception cref="InvalidOperationException">The asset has no descriptor.</exception>
    public byte[] ToRuntimeBytes()
    {
        if (_descriptor is null)
        {
            throw new InvalidOperationException("Behavior graph asset has no descriptor.");
        }

        return BehaviorGraphBinary.Write(_descriptor, _targetBrain);
    }

    /// <summary>
    /// Serializes the asset into the flat runtime <c>.acaciadata</c> envelope consumed by
    /// <see cref="DataBridge"/>. The envelope is intentionally a compiled payload carrier; graph
    /// authoring formats should compile to this representation before runtime load.
    /// </summary>
    /// <returns>A TOML string with a base64 encoded behavior graph runtime payload.</returns>
    public string ToAcaciaDataToml()
    {
        var bytes = Convert.ToBase64String(ToRuntimeBytes());
        return $"type = \"{AcaciaDataTypeName}\"\n{AcaciaDataRuntimeBytesBase64Field} = \"{bytes}\"";
    }

    /// <summary>Deserializes an asset previously produced by <see cref="ToRuntimeBytes"/>.</summary>
    /// <param name="bytes">The encoded bytes.</param>
    /// <returns>The reconstructed asset.</returns>
    /// <exception cref="ArgumentNullException"><paramref name="bytes"/> is <see langword="null"/>.</exception>
    /// <exception cref="InvalidDataException">The blob's magic or version is unrecognized, or it is malformed.</exception>
    public static BehaviorGraphAsset FromRuntimeBytes(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        var (descriptor, targetBrain) = BehaviorGraphBinary.Read(bytes);
        return new BehaviorGraphAsset(descriptor, targetBrain);
    }

    /// <summary>Deserializes a runtime <c>.acaciadata</c> field map into a behavior graph asset.</summary>
    internal static BehaviorGraphAsset FromAcaciaDataFields(IReadOnlyDictionary<string, object> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        if (!fields.TryGetValue(AcaciaDataRuntimeBytesBase64Field, out var value) || value is not string encoded)
        {
            throw new FormatException(
                $"BehaviorGraphAsset .acaciadata requires a string '{AcaciaDataRuntimeBytesBase64Field}' field.");
        }

        return FromRuntimeBytes(Convert.FromBase64String(encoded));
    }

    private static IReadOnlyList<LeafRequirement> CollectRequiredLeaves(BehaviorGraphDescriptor descriptor)
    {
        // Preserve first-seen order for stable, diffable output while de-duplicating.
        var seen = new HashSet<LeafRequirement>();
        var ordered = new List<LeafRequirement>();

        void Add(string? name, LeafKind kind)
        {
            if (name is not null)
            {
                var requirement = new LeafRequirement(name, kind);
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

    private static void CollectBtLeaves(BtNode node, Action<string?, LeafKind> add)
    {
        switch (node.Kind)
        {
            case BtNodeKind.Task:
                add(node.LeafName, LeafKind.Task);
                break;
            case BtNodeKind.Condition:
            case BtNodeKind.Guard:
                add(node.LeafName, LeafKind.Condition);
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

/// <summary>
/// Binary codec for <see cref="BehaviorGraphDescriptor"/>, mirroring <c>AnimationGraphBinary</c>: a
/// magic + version header followed by the regions. Strings are length-prefixed UTF-8 with a presence
/// byte for nullability; nullable enums use a presence byte plus the value.
/// </summary>
internal static class BehaviorGraphBinary
{
    private static readonly byte[] Magic = Encoding.ASCII.GetBytes("ACBG");
    private const ushort BinaryV1 = 1;

    internal static byte[] Write(BehaviorGraphDescriptor descriptor, string? targetBrain)
    {
        BehaviorGraphShapeValidator.Validate(descriptor);

        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, BehaviorGuards.StrictUtf8, leaveOpen: true);

        writer.Write(Magic);
        writer.Write(BinaryV1);
        writer.Write((ushort)0);

        WriteNullableString(writer, targetBrain);
        WriteString(writer, descriptor.RootRegion);

        writer.Write((uint)descriptor.Regions.Count);
        foreach (var region in descriptor.Regions)
        {
            WriteRegion(writer, region);
        }

        writer.Flush();
        return stream.ToArray();
    }

    internal static (BehaviorGraphDescriptor Descriptor, string? TargetBrain) Read(byte[] bytes)
    {
        try
        {
            using var stream = new MemoryStream(bytes, writable: false);
            using var reader = new BinaryReader(stream, BehaviorGuards.StrictUtf8, leaveOpen: true);

            Span<byte> magic = stackalloc byte[Magic.Length];
            var read = reader.Read(magic);
            if (read != Magic.Length || !magic.SequenceEqual(Magic))
            {
                throw new InvalidDataException("Behavior graph blob has an unexpected magic header.");
            }

            var version = reader.ReadUInt16();
            if (version != BinaryV1)
            {
                throw new InvalidDataException($"Unsupported behavior graph blob version '{version}'.");
            }

            _ = reader.ReadUInt16(); // reserved/padding

            var targetBrain = ReadNullableString(reader);
            var rootRegion = ReadString(reader);

            var regionCount = ReadCount(reader, "region");
            var regions = new List<RegionDescriptor>(regionCount);
            for (var i = 0; i < regionCount; i++)
            {
                regions.Add(ReadRegion(reader));
            }

            if (stream.Position != stream.Length)
            {
                throw new InvalidDataException("Behavior graph blob contains trailing bytes.");
            }

            var descriptor = new BehaviorGraphDescriptor(rootRegion, regions);
            BehaviorGraphShapeValidator.Validate(descriptor);
            return (descriptor, targetBrain);
        }
        catch (EndOfStreamException ex)
        {
            throw new InvalidDataException("Behavior graph blob ended unexpectedly.", ex);
        }
        catch (ArgumentException ex)
        {
            throw new InvalidDataException("Behavior graph blob contains an invalid descriptor.", ex);
        }
    }

    private static void WriteRegion(BinaryWriter writer, RegionDescriptor region)
    {
        WriteString(writer, region.Name);
        writer.Write((byte)region.Kind);

        if (region.Kind == RegionKind.Fsm)
        {
            WriteNullableString(writer, region.InitialState);

            writer.Write((uint)region.States.Count);
            foreach (var state in region.States)
            {
                WriteState(writer, state);
            }

            writer.Write((uint)region.Transitions.Count);
            foreach (var transition in region.Transitions)
            {
                WriteTransition(writer, transition);
            }
        }
        else
        {
            WriteNode(writer, region.Root);
        }
    }

    private static RegionDescriptor ReadRegion(BinaryReader reader)
    {
        var name = ReadString(reader);
        var kind = (RegionKind)reader.ReadByte();
        if (!Enum.IsDefined(kind))
        {
            throw new InvalidDataException($"Behavior graph blob contains an unknown region kind '{kind}'.");
        }

        if (kind == RegionKind.Fsm)
        {
            var initialState = ReadNullableString(reader);

            var stateCount = ReadCount(reader, "state");
            var states = new List<StateDescriptor>(stateCount);
            for (var i = 0; i < stateCount; i++)
            {
                states.Add(ReadState(reader));
            }

            var transitionCount = ReadCount(reader, "transition");
            var transitions = new List<TransitionDescriptor>(transitionCount);
            for (var i = 0; i < transitionCount; i++)
            {
                transitions.Add(ReadTransition(reader));
            }

            return new RegionDescriptor(name, RegionKind.Fsm, initialState, states, transitions);
        }

        var root = ReadNode(reader);
        return new RegionDescriptor(name, RegionKind.BehaviorTree, root: root);
    }

    private static void WriteState(BinaryWriter writer, StateDescriptor state)
    {
        WriteString(writer, state.Name);
        WriteStringList(writer, state.OnEnter);
        WriteStringList(writer, state.OnUpdate);
        WriteStringList(writer, state.OnExit);
        WriteNullableString(writer, state.Body);
        WriteNullableStatus(writer, state.Terminal);
    }

    private static StateDescriptor ReadState(BinaryReader reader)
    {
        var name = ReadString(reader);
        var onEnter = ReadStringList(reader);
        var onUpdate = ReadStringList(reader);
        var onExit = ReadStringList(reader);
        var body = ReadNullableString(reader);
        var terminal = ReadNullableStatus(reader);
        return new StateDescriptor(name, onEnter, onUpdate, onExit, body, terminal);
    }

    private static void WriteTransition(BinaryWriter writer, TransitionDescriptor transition)
    {
        WriteString(writer, transition.From);
        WriteString(writer, transition.To);
        writer.Write(transition.Priority);
        writer.Write(transition.Delay);
        WriteNullableString(writer, transition.Condition);
        WriteNullableString(writer, transition.Guard);
        WriteNullableStatus(writer, transition.OnStatus);
    }

    private static TransitionDescriptor ReadTransition(BinaryReader reader)
    {
        var from = ReadString(reader);
        var to = ReadString(reader);
        var priority = reader.ReadInt32();
        var delay = reader.ReadSingle();
        var condition = ReadNullableString(reader);
        var guard = ReadNullableString(reader);
        var onStatus = ReadNullableStatus(reader);
        return new TransitionDescriptor(from, to, priority, delay, condition, guard, onStatus);
    }

    private static void WriteNode(BinaryWriter writer, BtNode? node)
    {
        if (node is null)
        {
            throw new InvalidOperationException("Behavior-tree region has no root node.");
        }

        writer.Write((byte)node.Kind);
        WriteNullableString(writer, node.LeafName);
        writer.Write((byte)node.ParallelPolicy);
        writer.Write((byte)node.AbortPolicy);
        writer.Write(node.RepeatCount);
        writer.Write(node.Seconds);

        writer.Write((uint)node.Children.Count);
        foreach (var child in node.Children)
        {
            WriteNode(writer, child);
        }
    }

    private static BtNode ReadNode(BinaryReader reader)
    {
        var kind = (BtNodeKind)reader.ReadByte();
        if (!Enum.IsDefined(kind))
        {
            throw new InvalidDataException($"Behavior graph blob contains an unknown BT node kind '{kind}'.");
        }

        var leafName = ReadNullableString(reader);
        var parallelPolicy = (ParallelPolicy)reader.ReadByte();
        if (!Enum.IsDefined(parallelPolicy))
        {
            throw new InvalidDataException($"Behavior graph blob contains an unknown parallel policy '{parallelPolicy}'.");
        }

        var abortPolicy = (AbortPolicy)reader.ReadByte();
        if (!Enum.IsDefined(abortPolicy))
        {
            throw new InvalidDataException($"Behavior graph blob contains an unknown abort policy '{abortPolicy}'.");
        }

        var repeatCount = reader.ReadInt32();
        var seconds = reader.ReadSingle();

        var childCount = ReadCount(reader, "BT child");
        BtNode[] children;
        if (childCount == 0)
        {
            children = Array.Empty<BtNode>();
        }
        else
        {
            children = new BtNode[childCount];
            for (var i = 0; i < childCount; i++)
            {
                children[i] = ReadNode(reader);
            }
        }

        return new BtNode(kind, children, leafName, parallelPolicy, abortPolicy, repeatCount, seconds);
    }

    private static void WriteNullableStatus(BinaryWriter writer, LayerStatus? status)
    {
        writer.Write((byte)(status.HasValue ? 1 : 0));
        if (status.HasValue)
        {
            writer.Write((byte)status.Value);
        }
    }

    private static LayerStatus? ReadNullableStatus(BinaryReader reader)
    {
        var present = reader.ReadByte();
        if (present == 0)
        {
            return null;
        }

        if (present != 1)
        {
            throw new InvalidDataException($"Behavior graph blob contains an invalid nullable status marker '{present}'.");
        }

        var status = (LayerStatus)reader.ReadByte();
        if (!Enum.IsDefined(status))
        {
            throw new InvalidDataException($"Behavior graph blob contains an unknown layer status '{status}'.");
        }

        return status;
    }

    private static void WriteStringList(BinaryWriter writer, IReadOnlyList<string> values)
    {
        writer.Write((uint)values.Count);
        foreach (var value in values)
        {
            WriteString(writer, value);
        }
    }

    private static IReadOnlyList<string> ReadStringList(BinaryReader reader)
    {
        var count = ReadCount(reader, "string");
        if (count == 0)
        {
            return Array.Empty<string>();
        }

        var values = new string[count];
        for (var i = 0; i < count; i++)
        {
            values[i] = ReadString(reader);
        }

        return values;
    }

    private static void WriteNullableString(BinaryWriter writer, string? value)
    {
        writer.Write((byte)(value is null ? 0 : 1));
        if (value is not null)
        {
            WriteString(writer, value);
        }
    }

    private static string? ReadNullableString(BinaryReader reader)
    {
        var present = reader.ReadByte();
        if (present == 0)
        {
            return null;
        }

        if (present != 1)
        {
            throw new InvalidDataException($"Behavior graph blob contains an invalid nullable string marker '{present}'.");
        }

        return ReadString(reader);
    }

    private static void WriteString(BinaryWriter writer, string value)
    {
        var bytes = BehaviorGuards.StrictUtf8.GetBytes(value);
        writer.Write((uint)bytes.Length);
        writer.Write(bytes);
    }

    private static string ReadString(BinaryReader reader)
    {
        var length = reader.ReadUInt32();
        if (length == 0)
        {
            return string.Empty;
        }

        if (length > int.MaxValue)
        {
            throw new InvalidDataException("Behavior graph blob string is too large.");
        }

        if (reader.BaseStream.CanSeek && length > reader.BaseStream.Length - reader.BaseStream.Position)
        {
            throw new InvalidDataException("Behavior graph blob ended mid-string.");
        }

        var bytes = reader.ReadBytes((int)length);
        if (bytes.Length != length)
        {
            throw new InvalidDataException("Behavior graph blob ended mid-string.");
        }

        return BehaviorGuards.StrictUtf8.GetString(bytes);
    }

    private static int ReadCount(BinaryReader reader, string label)
    {
        var count = reader.ReadUInt32();
        if (count > int.MaxValue)
        {
            throw new InvalidDataException($"Behavior graph blob {label} count is too large.");
        }

        return (int)count;
    }
}
