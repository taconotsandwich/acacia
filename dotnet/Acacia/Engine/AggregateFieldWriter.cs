using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class AggregateFieldWriter
{
    private readonly System.IO.MemoryStream? _body;
    private readonly System.IO.BinaryWriter? _writer;
    private readonly AcaciaReferenceValueWriter? _referenceOwner;
    private readonly AcaciaReferenceValueWriter? _referenceWriter;
    private bool _finished;

    internal AggregateFieldWriter()
    {
        _body = new System.IO.MemoryStream();
        _writer = new System.IO.BinaryWriter(_body);
    }

    internal AggregateFieldWriter(AcaciaReferenceValueWriter writer)
    {
        ArgumentNullException.ThrowIfNull(writer);
        _referenceOwner = writer;
        _referenceWriter = writer.CreateNested();
    }

    public void Write<T>(byte tag, T value)
    {
        RequireOpen();
        byte[] encoded = ScriptCollectionCodec<T>.CreateValue(tag).Encode(value);
        CanonicalizeAggregateScalar(tag, encoded);
        if (_referenceWriter is not null)
        {
            _referenceWriter.WriteSerializedBytes(encoded);
            return;
        }
        _writer!.Write(encoded);
    }

    public void WriteAssetRef<TAsset>(AssetRef<TAsset> value)
        where TAsset : Asset => WriteGuid(value.Id.Value);

    public void WriteNode<TNode>(TNode? value)
        where TNode : Node
    {
        if (AcaciaScript.RequiresResolvedHashReferences && value is not null && !value.IsAlive)
        {
            throw new InvalidOperationException("A dead node cannot be encoded in an aggregate hash role.");
        }
        WriteGuid(value is { IsAlive: true } ? value.NodeId.Value : Guid.Empty);
    }

    public void WriteComponent<TComponent>(TComponent? value)
        where TComponent : Component
    {
        if (AcaciaScript.RequiresResolvedHashReferences && value is not null && !value.IsAlive)
        {
            throw new InvalidOperationException("A dead component cannot be encoded in an aggregate hash role.");
        }
        WriteGuid(value is { IsAlive: true } ? value.Node.NodeId.Value : Guid.Empty);
    }

    public void WriteSerializedReference<T>(T? value)
        where T : class
    {
        RequireOpen();
        if (_referenceWriter is null)
        {
            throw new InvalidOperationException("A serialized RID aggregate leaf requires a reference-owner writer.");
        }
        _referenceWriter.WriteReference(value);
    }

    public byte[] Finish()
    {
        RequireOpen();
        if (_referenceWriter is not null)
        {
            throw new InvalidOperationException(
                "A reference-bearing aggregate writer must be finished through FinishReference."
            );
        }
        _finished = true;
        _writer!.Flush();
        byte[] body = _body!.ToArray();
        byte[] payload = new byte[checked(sizeof(int) + body.Length)];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, body.Length);
        body.CopyTo(payload, sizeof(int));
        _writer.Dispose();
        _body.Dispose();
        return payload;
    }

    public void FinishReference()
    {
        RequireOpen();
        if (_referenceWriter is null || _referenceOwner is null)
        {
            throw new InvalidOperationException("A byte-only aggregate writer must be finished through Finish.");
        }
        _finished = true;
        _referenceOwner.AppendNestedAggregate(_referenceWriter);
    }

    private void WriteGuid(Guid value)
    {
        RequireOpen();
        Span<byte> bytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(value, bytes);
        if (_referenceWriter is not null)
        {
            _referenceWriter.WriteSerializedBytes(bytes);
            return;
        }
        _writer!.Write(bytes);
    }

    private void RequireOpen()
    {
        if (_finished)
            throw new InvalidOperationException("The aggregate field writer is already finished.");
    }

    private static void CanonicalizeAggregateScalar(byte tag, Span<byte> encoded)
    {
        if (tag == 3)
        {
            double value = System.Buffers.Binary.BinaryPrimitives.ReadDoubleLittleEndian(encoded);
            value =
                value == 0d ? 0d
                : double.IsNaN(value) ? BitConverter.Int64BitsToDouble(unchecked((long)0x7ff8_0000_0000_0000UL))
                : value;
            System.Buffers.Binary.BinaryPrimitives.WriteDoubleLittleEndian(encoded, value);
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
            Span<byte> laneBytes = encoded.Slice(lane * sizeof(float), sizeof(float));
            float value = System.Buffers.Binary.BinaryPrimitives.ReadSingleLittleEndian(laneBytes);
            value =
                value == 0f ? 0f
                : float.IsNaN(value) ? BitConverter.Int32BitsToSingle(unchecked((int)0x7fc0_0000U))
                : value;
            System.Buffers.Binary.BinaryPrimitives.WriteSingleLittleEndian(laneBytes, value);
        }
    }
}
