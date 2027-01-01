namespace Acacia.Engine.Zones;

public sealed class ZoneType<T> : IDisposable
{
    internal ulong Handle { get; private set; }
    private Func<T, SettingBlock>? _encode;
    private Func<SettingBlock, T>? _decode;
    private readonly SettingSchema? _expected;
    private readonly ZoneResolveMode _expectedMode;

    internal ZoneType(
        ulong handle,
        Func<T, SettingBlock> encode,
        Func<SettingBlock, T> decode,
        SettingSchema? expected = null,
        ZoneResolveMode expectedMode = default
    )
    {
        Handle = handle;
        _encode = encode;
        _decode = decode;
        _expected = expected;
        _expectedMode = expectedMode;
    }

    public SettingSchema Schema => Describe().Schema;

    public ZoneResolveMode ResolveMode => Describe().ResolveMode;

    private (SettingSchema Schema, ZoneResolveMode ResolveMode) Describe()
    {
        RequireLive();
        var described = ZoneException.Translate(() =>
            ZoneWire.DecodeSchema(
                ZoneNative.Read(
                    (buffer, size, needed) => NativeMethods.acacia_zone_type_schema(Handle, buffer, size, needed)
                )
            )
        );
        if (
            _expected != null
            && !ZoneWire
                .EncodeSchema(described.Schema, described.ResolveMode)
                .AsSpan()
                .SequenceEqual(ZoneWire.EncodeSchema(_expected, _expectedMode))
        )
        {
            throw new ZoneException(
                ZoneErrorCode.SchemaConflict,
                "Managed codec differs from the registered schema.",
                typeName: described.Schema.TypeName
            );
        }
        return described;
    }

    internal SettingBlock Encode(T value)
    {
        var (schema, resolveMode) = Describe();
        var block = ZoneException.Translate(() => _encode!(value));
        if (
            !ZoneWire
                .EncodeSchema(schema, resolveMode)
                .AsSpan()
                .SequenceEqual(ZoneWire.EncodeSchema(block.Schema, resolveMode))
        )
            throw new ZoneException(ZoneErrorCode.SchemaConflict, "Field block differs from its binding.");
        return block;
    }

    internal T Decode(SettingBlock block)
    {
        _ = Schema;
        return ZoneException.Translate(() => _decode!(block));
    }

    private void RequireLive()
    {
        if (Handle == 0)
            throw new ZoneException(ZoneErrorCode.StaleHandle, "Zone type binding was disposed.");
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
