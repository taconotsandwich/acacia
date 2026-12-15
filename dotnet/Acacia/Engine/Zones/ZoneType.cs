namespace Acacia.Engine.Zones;

public sealed class ZoneType<T> : IDisposable
{
    internal ulong Handle { get; private set; }
    private Func<T, ZoneFieldBlock>? _encode;
    private Func<ZoneFieldBlock, T>? _decode;
    private readonly ZoneSchema? _expected;

    internal ZoneType(
        ulong handle,
        Func<T, ZoneFieldBlock> encode,
        Func<ZoneFieldBlock, T> decode,
        ZoneSchema? expected = null
    )
    {
        Handle = handle;
        _encode = encode;
        _decode = decode;
        _expected = expected;
    }

    public ZoneSchema Schema
    {
        get
        {
            RequireLive();
            var schema = ZoneWire.DecodeSchema(
                ZoneNative.Read(
                    (buffer, size, needed) => NativeMethods.acacia_zone_type_schema(Handle, buffer, size, needed)
                )
            );
            if (
                _expected != null
                && !ZoneWire.EncodeSchema(schema).AsSpan().SequenceEqual(ZoneWire.EncodeSchema(_expected))
            )
            {
                throw new ZoneError(
                    ZoneErrorCode.SchemaConflict,
                    "Managed codec differs from the registered schema.",
                    typeName: schema.TypeName
                );
            }
            return schema;
        }
    }

    internal ZoneFieldBlock Encode(T value)
    {
        var schema = Schema;
        var block = _encode!(value);
        if (!ZoneWire.EncodeSchema(schema).AsSpan().SequenceEqual(ZoneWire.EncodeSchema(block.Schema)))
            throw new ZoneError(ZoneErrorCode.SchemaConflict, "Field block differs from its binding.");
        return block;
    }

    internal T Decode(ZoneFieldBlock block)
    {
        _ = Schema;
        return _decode!(block);
    }

    private void RequireLive()
    {
        if (Handle == 0)
            throw new ZoneError(ZoneErrorCode.StaleHandle, "Zone type binding was disposed.");
    }

    public void Dispose()
    {
        if (Handle == 0)
            return;
        ulong handle = Handle;
        Handle = 0;
        _encode = null;
        _decode = null;
        ZoneNative.Check(NativeMethods.acacia_zone_type_release(handle));
    }
}
