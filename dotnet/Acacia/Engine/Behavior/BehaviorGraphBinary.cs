#nullable enable

using System.Text;

namespace Acacia.Engine.Behavior;

/// <summary>
/// Binary codec for <see cref="BehaviorGraphDescriptor"/>, mirroring <c>AnimationGraphBinary</c>: a
/// magic + version header followed by the regions. Strings are length-prefixed UTF-8 with a presence
/// byte for nullability; nullable enums use a presence byte plus the value.
/// </summary>
internal static class BehaviorGraphBinary
{
    private static readonly byte[] Magic = Encoding.ASCII.GetBytes("ACBG");
    internal const ushort BinaryVersion = 0;

    internal static byte[] Write(BehaviorGraphDescriptor descriptor, string? targetBrain, byte[]? sourceSection = null)
    {
        BehaviorGraphShapeValidator.Validate(descriptor);

        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, RuntimeReferenceGuards.StrictUtf8, leaveOpen: true);

        writer.Write(Magic);
        writer.Write(BinaryVersion);
        writer.Write((ushort)descriptor.RootCompletion);

        WriteNullableString(writer, targetBrain);
        WriteString(writer, descriptor.RootRegion);

        writer.Write((uint)descriptor.Regions.Count);
        foreach (var region in descriptor.Regions)
        {
            WriteRegion(writer, region);
        }

        if (sourceSection is not null)
        {
            writer.Write(sourceSection);
        }

        writer.Flush();
        return stream.ToArray();
    }

    /// <remarks>
    /// <c>SourceSection</c> names the authored elements the graph came from. Only the native runtime
    /// reads it, so it stays opaque here and <see cref="Write"/> puts it back unchanged.
    /// </remarks>
    internal static (BehaviorGraphDescriptor Descriptor, string? TargetBrain, byte[]? SourceSection) Read(byte[] bytes)
    {
        try
        {
            using var stream = new MemoryStream(bytes, writable: false);
            using var reader = new BinaryReader(stream, RuntimeReferenceGuards.StrictUtf8, leaveOpen: true);

            Span<byte> magic = stackalloc byte[Magic.Length];
            var read = reader.Read(magic);
            if (read != Magic.Length || !magic.SequenceEqual(Magic))
            {
                throw new InvalidDataException("Behavior graph blob has an unexpected magic header.");
            }

            var version = reader.ReadUInt16();
            if (version != BinaryVersion)
            {
                throw new InvalidDataException(
                    $"Behavior graph blob: unsupported version {version}; expected {BinaryVersion}."
                );
            }

            var rootCompletion = (RootCompletion)reader.ReadUInt16();

            var targetBrain = ReadNullableString(reader);
            var rootRegion = ReadString(reader);

            var regionCount = ReadCount(reader, "region");
            var regions = new List<RegionDescriptor>(regionCount);
            for (var i = 0; i < regionCount; i++)
            {
                regions.Add(ReadRegion(reader));
            }

            var sourceSection = ReadSourceSection(stream, reader, bytes);

            var descriptor = new BehaviorGraphDescriptor(rootRegion, regions, rootCompletion);
            BehaviorGraphShapeValidator.Validate(descriptor);
            return (descriptor, targetBrain, sourceSection);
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

    private static byte[]? ReadSourceSection(MemoryStream stream, BinaryReader reader, byte[] bytes)
    {
        var start = (int)stream.Position;
        if (start == bytes.Length)
        {
            return null;
        }

        if (bytes.Length - start < sizeof(uint) || reader.ReadUInt32() != bytes.Length - stream.Position)
        {
            throw new InvalidDataException("Behavior graph blob contains trailing bytes.");
        }

        return bytes[start..];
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
        if (!EnumGuards.IsDefined(kind))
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
        WriteTaskConfig(writer, node.TaskConfig);

        writer.Write((uint)node.Children.Count);
        foreach (var child in node.Children)
        {
            WriteNode(writer, child);
        }
    }

    private static BtNode ReadNode(BinaryReader reader)
    {
        var kind = (BtNodeKind)reader.ReadByte();
        if (!EnumGuards.IsDefined(kind))
        {
            throw new InvalidDataException($"Behavior graph blob contains an unknown BT node kind '{kind}'.");
        }

        var leafName = ReadNullableString(reader);
        var parallelPolicy = (ParallelPolicy)reader.ReadByte();
        if (!EnumGuards.IsDefined(parallelPolicy))
        {
            throw new InvalidDataException(
                $"Behavior graph blob contains an unknown parallel policy '{parallelPolicy}'."
            );
        }

        var abortPolicy = (AbortPolicy)reader.ReadByte();
        if (!EnumGuards.IsDefined(abortPolicy))
        {
            throw new InvalidDataException($"Behavior graph blob contains an unknown abort policy '{abortPolicy}'.");
        }

        var repeatCount = reader.ReadInt32();
        var seconds = reader.ReadSingle();
        var taskConfig = ReadTaskConfig(reader);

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

        return new BtNode(kind, children, leafName, parallelPolicy, abortPolicy, repeatCount, seconds, taskConfig);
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
            throw new InvalidDataException(
                $"Behavior graph blob contains an invalid nullable status marker '{present}'."
            );
        }

        var status = (LayerStatus)reader.ReadByte();
        if (!EnumGuards.IsDefined(status))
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
            throw new InvalidDataException(
                $"Behavior graph blob contains an invalid nullable string marker '{present}'."
            );
        }

        return ReadString(reader);
    }

    private static void WriteString(BinaryWriter writer, string value)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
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

        return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
    }

    private static void WriteTaskConfig(BinaryWriter writer, BehaviorTaskConfig? config)
    {
        if (config is null)
        {
            writer.Write((byte)0);
            return;
        }

        byte[] bytes = config.ToBytes();
        writer.Write((byte)1);
        writer.Write((uint)bytes.Length);
        writer.Write(bytes);
    }

    private static BehaviorTaskConfig? ReadTaskConfig(BinaryReader reader)
    {
        switch (reader.ReadByte())
        {
            case 0:
                return null;
            case 1:
                int length = ReadCount(reader, "task configuration byte");
                if (length > reader.BaseStream.Length - reader.BaseStream.Position)
                {
                    throw new EndOfStreamException();
                }

                return BehaviorTaskConfig.FromBytes(reader.ReadBytes(length));
            default:
                throw new InvalidDataException(
                    "Behavior graph blob contains an invalid task configuration presence byte."
                );
        }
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
