using System.Buffers.Binary;
using System.ComponentModel;
using System.Text;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class AcaciaReferenceValueWriter
{
    private readonly ScriptReferenceGraphCapture? _graph;
    private readonly List<byte> _bytes = new();
    private readonly List<ScriptReferenceCanonicalSlot>? _canonicalSlots;
    private bool _finished;

    internal AcaciaReferenceValueWriter(ScriptReferenceGraphCapture graph)
    {
        _graph = graph;
    }

    internal static AcaciaReferenceValueWriter CreateNonReference() => new();

    private AcaciaReferenceValueWriter() { }

    private AcaciaReferenceValueWriter(bool canonical)
    {
        if (!canonical)
            throw new ArgumentOutOfRangeException(nameof(canonical));
        _canonicalSlots = new List<ScriptReferenceCanonicalSlot>();
    }

    public void WriteUnmanaged<T>(T value, byte serializedTypeTag)
        where T : unmanaged => Append(ScriptReferenceWireEncoding.EncodeUnmanaged(value, serializedTypeTag));

    public void WriteString(string? value)
    {
        ThrowIfFinished();
        byte[] bytes;
        try
        {
            bytes = ScriptReferenceWireEncoding.EncodeNullableString(value);
        }
        catch (EncoderFallbackException error)
        {
            throw new ArgumentException(
                "A serialized reference string must contain valid Unicode.",
                nameof(value),
                error
            );
        }
        Append(bytes);
    }

    public void WriteReference(object? value)
    {
        if (_canonicalSlots is not null)
        {
            int offset = _bytes.Count;
            Span<byte> placeholder = stackalloc byte[sizeof(ulong)];
            placeholder.Clear();
            Append(placeholder);
            _canonicalSlots.Add(
                new ScriptReferenceCanonicalSlot(offset, ScriptReferenceCanonicalIdentity.Create(value))
            );
            return;
        }

        if (_graph is null)
        {
            throw new InvalidOperationException("A non-reference value writer cannot encode serialized reference IDs.");
        }

        ulong encoded = _graph.EncodeReference(value);
        Span<byte> bytes = stackalloc byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(bytes, encoded);
        Append(bytes);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public void WriteCollectionValue<T>(
        T value,
        byte serializedTypeTag,
        Func<T, byte[]>? encodeAggregate,
        Func<byte[], T>? decodeAggregate,
        bool isHashRole
    )
    {
        ScriptCollectionCodec<T> codec =
            serializedTypeTag == ScriptReferenceWireEncoding.FixedTagReferenceRid
                ? encodeAggregate is null && decodeAggregate is null
                    ? ScriptCollectionCodec<T>.CreateReferenceRid()
                    : throw new InvalidOperationException(
                        "A direct RID collection role cannot carry aggregate codec delegates."
                    )
                : AcaciaScript.CreateCollectionRoleCodec(
                    serializedTypeTag,
                    encodeAggregate,
                    decodeAggregate,
                    isHashRole
                );
        codec.WriteDetachedValue(this, value);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public void WriteReferenceAggregateCollectionValue<T>(
        T value,
        AcaciaReferenceValueEncoder<T> encodeAggregate,
        AcaciaReferenceAggregateDecoder<T> decodeAggregate,
        bool isHashRole
    )
    {
        ScriptCollectionCodec<T> codec = AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
            encodeAggregate,
            decodeAggregate,
            isHashRole
        );
        codec.WriteDetachedValue(this, value);
    }

    public void WriteAggregate<T>(T value, AcaciaReferenceValueEncoder<T> encoder)
    {
        ArgumentNullException.ThrowIfNull(encoder);
        AcaciaReferenceValueWriter nested = CreateNested();
        encoder(nested, value);
        AppendNestedAggregate(nested);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public void WriteEncodedAggregate(byte[] value)
    {
        ArgumentNullException.ThrowIfNull(value);
        if (value.Length < sizeof(int))
        {
            throw new ArgumentException("An encoded aggregate value is missing its body-length prefix.", nameof(value));
        }
        int bodyLength = BinaryPrimitives.ReadInt32LittleEndian(value);
        if (bodyLength < 0 || bodyLength != value.Length - sizeof(int))
        {
            throw new ArgumentException(
                $"An encoded aggregate value declared body length {bodyLength} but supplied "
                    + $"{value.Length - sizeof(int)} bytes.",
                nameof(value)
            );
        }
        Append(value);
    }

    internal void WriteSerializedBytes(ReadOnlySpan<byte> value) => Append(value);

    internal AcaciaReferenceValueWriter CreateNested() =>
        _canonicalSlots is not null ? new AcaciaReferenceValueWriter(canonical: true)
        : _graph is not null ? new AcaciaReferenceValueWriter(_graph)
        : CreateNonReference();

    internal void AppendNestedAggregate(AcaciaReferenceValueWriter nested)
    {
        ArgumentNullException.ThrowIfNull(nested);
        if (
            (_canonicalSlots is null) != (nested._canonicalSlots is null)
            || (_graph is null) != (nested._graph is null)
        )
        {
            throw new InvalidOperationException("An aggregate reference value writer cannot mix encoding modes.");
        }

        if (_canonicalSlots is null)
        {
            byte[] body = nested.Finish();
            WriteInt32(body.Length);
            Append(body);
            return;
        }

        ScriptReferenceCanonicalValue canonical = nested.FinishCanonical();
        WriteInt32(canonical.Bytes.Length);
        int bodyOffset = _bytes.Count;
        Append(canonical.Bytes);
        foreach (ScriptReferenceCanonicalSlot slot in canonical.Slots)
        {
            _canonicalSlots.Add(slot with { Offset = checked(bodyOffset + slot.Offset) });
        }
    }

    internal static ScriptReferenceCanonicalValue Canonicalize<T>(T value, AcaciaReferenceValueEncoder<T> encoder)
    {
        ArgumentNullException.ThrowIfNull(encoder);
        var writer = new AcaciaReferenceValueWriter(canonical: true);
        encoder(writer, value);
        return writer.FinishCanonical();
    }

    internal byte[] Finish()
    {
        ThrowIfFinished();
        if (_canonicalSlots is not null)
        {
            throw new InvalidOperationException(
                "A canonical reference value writer must be finished as a canonical value."
            );
        }
        _finished = true;
        return _bytes.ToArray();
    }

    private ScriptReferenceCanonicalValue FinishCanonical()
    {
        ThrowIfFinished();
        if (_canonicalSlots is null)
        {
            throw new InvalidOperationException(
                "A graph reference value writer cannot be finished as a canonical value."
            );
        }
        _finished = true;
        return new ScriptReferenceCanonicalValue(_bytes.ToArray(), _canonicalSlots.ToArray());
    }

    private void WriteInt32(int value)
    {
        Span<byte> bytes = stackalloc byte[sizeof(int)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, value);
        Append(bytes);
    }

    private void Append(ReadOnlySpan<byte> value)
    {
        ThrowIfFinished();
        int oldCount = _bytes.Count;
        int newCount = checked(oldCount + value.Length);
        if (_bytes.Capacity < newCount)
            _bytes.Capacity = newCount;
        for (int index = 0; index < value.Length; index++)
            _bytes.Add(value[index]);
    }

    private void ThrowIfFinished()
    {
        if (_finished)
            throw new InvalidOperationException("A finished reference value cannot be modified.");
    }
}
