using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Acacia.Shared;

namespace Acacia.Engine;

[System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class AggregateFieldReader
{
    private readonly System.IO.MemoryStream _body;
    private readonly System.IO.BinaryReader _reader;
    private readonly AcaciaReferenceValueResolver? _referenceResolver;
    private bool _finished;

    internal AggregateFieldReader(byte[] payload)
        : this(payload, referenceResolver: null) { }

    internal AggregateFieldReader(byte[] payload, AcaciaReferenceValueResolver? referenceResolver)
    {
        ArgumentNullException.ThrowIfNull(payload);
        if (payload.Length < sizeof(int))
            throw new InvalidOperationException("A dynamic aggregate element is missing its body-length prefix.");
        int bodyLength = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (bodyLength < 0 || bodyLength != payload.Length - sizeof(int))
        {
            throw new InvalidOperationException(
                $"A dynamic aggregate element declared body length {bodyLength} but supplied "
                    + $"{payload.Length - sizeof(int)} bytes."
            );
        }
        _body = new System.IO.MemoryStream(payload, sizeof(int), bodyLength, writable: false);
        _reader = new System.IO.BinaryReader(_body);
        _referenceResolver = referenceResolver;
    }

    public T Read<T>(byte tag)
    {
        RequireOpen();
        int length;
        if (tag == ScriptFieldTagContract.String)
        {
            int stringLength = ReadInt32();
            if (stringLength < -1)
                throw new InvalidOperationException("A dynamic aggregate string has an invalid length prefix.");
            length = stringLength < 0 ? sizeof(int) : checked(sizeof(int) + stringLength);
            byte[] payload = new byte[length];
            System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, stringLength);
            if (stringLength > 0)
                ReadExactly(payload.AsSpan(sizeof(int)));
            return ScriptCollectionCodec<T>.CreateValue(tag).Decode(payload);
        }

        length = ScriptCollectionCodec<T>.FixedSizeForTag(tag);
        byte[] encoded = new byte[length];
        ReadExactly(encoded);
        RequireCanonicalAggregateScalar(tag, encoded);
        return ScriptCollectionCodec<T>.CreateValue(tag).Decode(encoded);
    }

    public AssetRef<TAsset> ReadAssetRef<TAsset>()
        where TAsset : Asset => AssetRef<TAsset>.From(ReadGuid());

    public TNode? ReadNode<TNode>()
        where TNode : Node
    {
        Guid id = ReadGuid();
        if (id == Guid.Empty)
            return null;
        TNode? value = World.TryGetNode(new NodeId(id), out Node? node) ? node as TNode : null;
        if (AcaciaScript.RequiresResolvedHashReferences && value == null)
        {
            throw new InvalidOperationException(
                "An unresolved node identity cannot be decoded from an aggregate hash role."
            );
        }
        return value;
    }

    public TComponent? ReadComponent<TComponent>()
        where TComponent : Component
    {
        Guid id = ReadGuid();
        if (id == Guid.Empty)
            return null;
        TComponent? value =
            World.TryGetNode(new NodeId(id), out Node? node) && node != null && node.TryGet(out TComponent? component)
                ? component
                : null;
        if (AcaciaScript.RequiresResolvedHashReferences && value == null)
        {
            throw new InvalidOperationException(
                "An unresolved component identity cannot be decoded from an aggregate hash role."
            );
        }
        return value;
    }

    public T? ReadSerializedReference<T>(string aggregatePath)
        where T : class
    {
        RequireOpen();
        ArgumentException.ThrowIfNullOrWhiteSpace(aggregatePath);
        if (_referenceResolver is null)
        {
            throw new InvalidOperationException("A serialized RID aggregate leaf requires a reference-owner resolver.");
        }

        Span<byte> bytes = stackalloc byte[sizeof(ulong)];
        ReadExactly(bytes);
        ulong referenceId = System.Buffers.Binary.BinaryPrimitives.ReadUInt64LittleEndian(bytes);
        if (referenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException($"A serialized RID aggregate leaf contains invalid RID {referenceId}.");
        }
        object? resolved = _referenceResolver(aggregatePath, referenceId);
        if (resolved is null)
            return null;
        if (ScriptReferenceRuntime.ReadReferenceValue(resolved) is T typed)
            return typed;
        throw new InvalidOperationException(
            $"Native reference contract validation returned an object incompatible with aggregate leaf '{aggregatePath}"
                + "'."
        );
    }

    public void Finish()
    {
        RequireOpen();
        if (_body.Position != _body.Length)
        {
            throw new InvalidOperationException(
                $"A dynamic aggregate decoder left {_body.Length - _body.Position} trailing body bytes."
            );
        }
        _finished = true;
        _reader.Dispose();
        _body.Dispose();
    }

    private Guid ReadGuid()
    {
        RequireOpen();
        Span<byte> bytes = stackalloc byte[16];
        ReadExactly(bytes);
        return UuidConvert.FromBigEndian(bytes);
    }

    private int ReadInt32()
    {
        Span<byte> bytes = stackalloc byte[sizeof(int)];
        ReadExactly(bytes);
        return System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(bytes);
    }

    private void ReadExactly(Span<byte> destination)
    {
        int offset = 0;
        while (offset < destination.Length)
        {
            int read = _reader.Read(destination.Slice(offset));
            if (read == 0)
                throw new InvalidOperationException(
                    "A dynamic aggregate element ended before all declared leaves were decoded."
                );
            offset += read;
        }
    }

    private void RequireOpen()
    {
        if (_finished)
            throw new InvalidOperationException("The aggregate field reader is already finished.");
    }

    private static void RequireCanonicalAggregateScalar(byte tag, ReadOnlySpan<byte> encoded)
    {
        if (tag == 2)
        {
            if (encoded[0] > 1)
                throw new InvalidOperationException("A dynamic aggregate boolean is not canonically encoded.");
            return;
        }

        if (tag == 3)
        {
            long bits = System.Buffers.Binary.BinaryPrimitives.ReadInt64LittleEndian(encoded);
            double value = BitConverter.Int64BitsToDouble(bits);
            long canonical =
                value == 0d ? 0
                : double.IsNaN(value) ? unchecked((long)0x7ff8_0000_0000_0000UL)
                : bits;
            if (bits != canonical)
                throw new InvalidOperationException("A dynamic aggregate double is not canonically encoded.");
            return;
        }

        int laneCount = tag switch
        {
            0 => 1,
            8 => 2,
            9 => 3,
            10 or 11 => 4,
            _ => 0,
        };
        for (int lane = 0; lane < laneCount; lane++)
        {
            int bits = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(
                encoded.Slice(lane * sizeof(float), sizeof(float))
            );
            float value = BitConverter.Int32BitsToSingle(bits);
            int canonical =
                value == 0f ? 0
                : float.IsNaN(value) ? unchecked((int)0x7fc0_0000U)
                : bits;
            if (bits != canonical)
                throw new InvalidOperationException("A dynamic aggregate float lane is not canonically encoded.");
        }
    }
}
