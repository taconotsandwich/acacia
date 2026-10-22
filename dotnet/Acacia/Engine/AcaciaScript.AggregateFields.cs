using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public abstract partial class AcaciaScript {

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldWriter BeginAggregateWrite() => new();

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldReader BeginAggregateRead(byte[] payload) => new(payload);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldWriter BeginAggregateReferenceWrite(
        AcaciaReferenceValueWriter writer) => new(writer);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldReader BeginAggregateReferenceRead(
        byte[] payload,
        AcaciaReferenceValueResolver resolver) => new(payload, resolver);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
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

        public void WriteAssetRef<TAsset>(AssetRef<TAsset> value) where TAsset : Asset
            => WriteGuid(value.Id.Value);

        public void WriteNode<TNode>(TNode? value) where TNode : Node
        {
            if (RequiresResolvedHashReferences && value is not null && !value.IsAlive)
            {
                throw new InvalidOperationException(
                    "A dead node cannot be encoded in an aggregate hash role.");
            }
            WriteGuid(value is { IsAlive: true } ? value.Id.Value : Guid.Empty);
        }

        public void WriteComponent<TComponent>(TComponent? value) where TComponent : Component
        {
            if (RequiresResolvedHashReferences && value is not null && !value.IsAlive)
            {
                throw new InvalidOperationException(
                    "A dead component cannot be encoded in an aggregate hash role.");
            }
            WriteGuid(value is { IsAlive: true } ? value.Node.Id.Value : Guid.Empty);
        }

        public void WriteSerializedReference<T>(T? value) where T : class
        {
            RequireOpen();
            if (_referenceWriter is null)
            {
                throw new InvalidOperationException(
                    "A serialized RID aggregate leaf requires a reference-owner writer.");
            }
            _referenceWriter.WriteReference(value);
        }

        public byte[] Finish()
        {
            RequireOpen();
            if (_referenceWriter is not null)
            {
                throw new InvalidOperationException(
                    "A reference-bearing aggregate writer must be finished through FinishReference.");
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
                throw new InvalidOperationException(
                    "A byte-only aggregate writer must be finished through Finish.");
            }
            _finished = true;
            _referenceOwner.AppendNestedAggregate(_referenceWriter);
        }

        private void WriteGuid(Guid value)
        {
            RequireOpen();
            Span<byte> bytes = stackalloc byte[16];
            unsafe
            {
                fixed (byte* pointer = bytes)
                    UuidConvert.ToBigEndian(value, pointer);
            }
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
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public sealed class AggregateFieldReader
    {
        private readonly System.IO.MemoryStream _body;
        private readonly System.IO.BinaryReader _reader;
        private readonly AcaciaReferenceValueResolver? _referenceResolver;
        private bool _finished;

        internal AggregateFieldReader(byte[] payload)
            : this(payload, referenceResolver: null)
        {
        }

        internal AggregateFieldReader(
            byte[] payload,
            AcaciaReferenceValueResolver? referenceResolver)
        {
            ArgumentNullException.ThrowIfNull(payload);
            if (payload.Length < sizeof(int))
                throw new InvalidOperationException("A dynamic aggregate element is missing its body-length prefix.");
            int bodyLength = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(payload);
            if (bodyLength < 0 || bodyLength != payload.Length - sizeof(int))
            {
                throw new InvalidOperationException(
                    $"A dynamic aggregate element declared body length {bodyLength} but supplied {payload.Length - sizeof(int)} bytes.");
            }
            _body = new System.IO.MemoryStream(payload, sizeof(int), bodyLength, writable: false);
            _reader = new System.IO.BinaryReader(_body);
            _referenceResolver = referenceResolver;
        }

        public T Read<T>(byte tag)
        {
            RequireOpen();
            int length;
            if (tag == 13)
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

        public AssetRef<TAsset> ReadAssetRef<TAsset>() where TAsset : Asset
            => AssetRef<TAsset>.From(ReadGuid());

        public TNode? ReadNode<TNode>() where TNode : Node
        {
            Guid id = ReadGuid();
            if (id == Guid.Empty)
                return null;
            TNode? value = World.TryGetNode(new NodeId(id), out Node? node) ? node as TNode : null;
            if (RequiresResolvedHashReferences && value == null)
            {
                throw new InvalidOperationException(
                    "An unresolved node identity cannot be decoded from an aggregate hash role.");
            }
            return value;
        }

        public TComponent? ReadComponent<TComponent>() where TComponent : Component
        {
            Guid id = ReadGuid();
            if (id == Guid.Empty)
                return null;
            TComponent? value = World.TryGetNode(new NodeId(id), out Node? node)
                && node != null
                && node.TryGet(out TComponent? component)
                ? component
                : null;
            if (RequiresResolvedHashReferences && value == null)
            {
                throw new InvalidOperationException(
                    "An unresolved component identity cannot be decoded from an aggregate hash role.");
            }
            return value;
        }

        public T? ReadSerializedReference<T>(string aggregatePath) where T : class
        {
            RequireOpen();
            ArgumentException.ThrowIfNullOrWhiteSpace(aggregatePath);
            if (_referenceResolver is null)
            {
                throw new InvalidOperationException(
                    "A serialized RID aggregate leaf requires a reference-owner resolver.");
            }

            Span<byte> bytes = stackalloc byte[sizeof(ulong)];
            ReadExactly(bytes);
            ulong referenceId = System.Buffers.Binary.BinaryPrimitives.ReadUInt64LittleEndian(bytes);
            if (referenceId > ReferenceAttachment.MaxReferenceId)
            {
                throw new InvalidOperationException(
                    $"A serialized RID aggregate leaf contains invalid RID {referenceId}.");
            }
            object? resolved = _referenceResolver(aggregatePath, referenceId);
            if (resolved is null)
                return null;
            if (resolved is T typed)
                return typed;
            throw new InvalidOperationException(
                $"Native reference contract validation returned an object incompatible with aggregate leaf '{aggregatePath}'.");
        }

        public void Finish()
        {
            RequireOpen();
            if (_body.Position != _body.Length)
            {
                throw new InvalidOperationException(
                    $"A dynamic aggregate decoder left {_body.Length - _body.Position} trailing body bytes.");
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
            unsafe
            {
                fixed (byte* pointer = bytes)
                    return UuidConvert.FromBigEndian(pointer);
            }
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
                    throw new InvalidOperationException("A dynamic aggregate element ended before all declared leaves were decoded.");
                offset += read;
            }
        }

        private void RequireOpen()
        {
            if (_finished)
                throw new InvalidOperationException("The aggregate field reader is already finished.");
        }
    }

    private static void CanonicalizeAggregateScalar(byte tag, Span<byte> encoded)
    {
        if (tag == 3)
        {
            double value = System.Buffers.Binary.BinaryPrimitives.ReadDoubleLittleEndian(encoded);
            value = value == 0d
                ? 0d
                : double.IsNaN(value)
                    ? BitConverter.Int64BitsToDouble(unchecked((long)0x7ff8_0000_0000_0000UL))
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
            value = value == 0f
                ? 0f
                : float.IsNaN(value)
                    ? BitConverter.Int32BitsToSingle(unchecked((int)0x7fc0_0000U))
                    : value;
            System.Buffers.Binary.BinaryPrimitives.WriteSingleLittleEndian(laneBytes, value);
        }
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
            long canonical = value == 0d
                ? 0
                : double.IsNaN(value)
                    ? unchecked((long)0x7ff8_0000_0000_0000UL)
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
                encoded.Slice(lane * sizeof(float), sizeof(float)));
            float value = BitConverter.Int32BitsToSingle(bits);
            int canonical = value == 0f
                ? 0
                : float.IsNaN(value)
                    ? unchecked((int)0x7fc0_0000U)
                    : bits;
            if (bits != canonical)
                throw new InvalidOperationException("A dynamic aggregate float lane is not canonically encoded.");
        }
    }

    /// <summary>
    /// The script currently executing a lifecycle callback (Awake, Start,
    /// Update, FixedUpdate, LateUpdate). Set by <see cref="ScriptBridge"/>
    /// before each callback and cleared after, so ambient APIs can resolve
    /// the calling script's entity.
    /// </summary>
    [ThreadStatic]
    internal static AcaciaScript? Current;

    // -----------------------------------------------------------------
    // Async cancellation tokens (Phase 5)
    // -----------------------------------------------------------------

    private CancellationTokenSource _destroyCts = new();
    private CancellationTokenSource? _disableCts;

    /// <summary>
    /// Cancelled just before <c>OnDestroy()</c> fires. Use this to bind
    /// long-running async operations to the lifetime of this behaviour.
    /// </summary>
    public CancellationToken Destroyed => _destroyCts.Token;

    /// <summary>Whether the script was destroyed or released.</summary>
    internal bool IsDestroyed => _destroyCts.IsCancellationRequested;

    /// <summary>Whether the script's <c>OnEnable</c> ran and its <c>OnDisable</c> has not since.</summary>
    internal bool IsLifecycleActive => _lifecycleActive == true;

    /// <summary>
    /// Cancelled on <c>OnDisable()</c>, reset on <c>OnEnable()</c>. Use this
    /// for async work that should stop when the behaviour is disabled.
    /// </summary>
    public CancellationToken Disabled =>
        _disableCts?.Token ?? CancellationToken.None;

    /// <summary>Cancel the destroy token. Called by ScriptBridge before OnDestroy.</summary>
    internal void CancelDestroy()
    {
        _destroyCts.Cancel();
    }

    /// <summary>Cancel the disable token. Called by ScriptBridge before OnDisable.</summary>
    internal void CancelDisable()
    {
        _disableCts?.Cancel();
    }

    /// <summary>Reset the disable token source. Called by ScriptBridge before OnEnable.</summary>
    internal void ResetDisableToken()
    {
        _disableCts?.Dispose();
        _disableCts = new CancellationTokenSource();
    }

    internal bool TryActivateLifecycle()
    {
        if (_lifecycleActive == true)
            return false;

        ResetDisableToken();
        SetManagedEnabled(true);
        _lifecycleActive = true;
        return true;
    }

    internal bool TryDeactivateLifecycle()
    {
        if (_lifecycleActive == false)
            return false;

        _lifecycleActive = false;
        try
        {
            CancelDisable();
        }
        finally
        {
            SetManagedEnabled(false);
        }
        return true;
    }

    internal void DeactivateLifecycleForRelease()
    {
        _lifecycleActive = false;
        try
        {
            CancelDestroy();
        }
        finally
        {
            try
            {
                CancelDisable();
            }
            finally
            {
                SetManagedEnabled(false);
            }
        }
    }

    internal void BindDimensionalTransform(Entity entity)
    {
        if (this is AcaciaScript3D script3D)
        {
            if (!ComponentRegistry.TryGet<Transform3D>(entity, out var transform3D))
                throw new InvalidOperationException(
                    $"Script {GetType().FullName} requires Transform3D, but its node does not have one.");
            script3D.Transform3D = transform3D!;
        }

        if (this is AcaciaScript2D script2D)
        {
            if (!ComponentRegistry.TryGet<Transform2D>(entity, out var transform2D))
                throw new InvalidOperationException(
                    $"Script {GetType().FullName} requires Transform2D, but its node does not have one.");
            script2D.Transform2D = transform2D!;
        }
    }

    protected AcaciaScript()
    {
        _disableCts = new CancellationTokenSource();
        Events.Track(this);
        ScriptSerializer.Track(this);
    }
}
