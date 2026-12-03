using Acacia.Engine.Serialization;

namespace Acacia.Engine.Zones;

public static partial class Zones
{
    public static void Install() => ZoneNative.Check(NativeMethods.acacia_zone_install());
}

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
        ZoneSchema? expected = null)
    {
        Handle = handle; _encode = encode; _decode = decode; _expected = expected;
    }
    public ZoneSchema Schema
    {
        get
        {
            RequireLive();
            var schema = ZoneWire.DecodeSchema(ZoneNative.Read((buffer, size, needed) =>
                NativeMethods.acacia_zone_type_schema(Handle, buffer, size, needed)));
            if (_expected != null
                && !ZoneWire.EncodeSchema(schema).AsSpan().SequenceEqual(ZoneWire.EncodeSchema(_expected)))
            {
                throw new ZoneError(
                    ZoneErrorCode.SchemaConflict,
                    "Managed codec differs from the registered schema.",
                    typeName: schema.TypeName);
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
    internal T Decode(ZoneFieldBlock block) { _ = Schema; return _decode!(block); }
    private void RequireLive()
    {
        if (Handle == 0) throw new ZoneError(ZoneErrorCode.StaleHandle, "Zone type binding was disposed.");
    }
    public void Dispose()
    {
        if (Handle == 0) return;
        ulong handle = Handle; Handle = 0; _encode = null; _decode = null;
        ZoneNative.Check(NativeMethods.acacia_zone_type_release(handle));
    }
}

public static class ZoneOverrideRegistry
{
    [ThreadStatic] private static ZoneRegistration? _active;
    public static ZoneRegistration BeginRegistration(string owner)
    {
        Zones.Install();
        if (_active != null)
            throw new ZoneError(ZoneErrorCode.SchemaConflict, "Another owner registration is pending.");
        unsafe
        {
            byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(owner);
            ulong handle;
            fixed (byte* ptr = bytes)
            {
                ZoneNative.Check(NativeMethods.acacia_zone_registry_begin_registration(
                    (IntPtr)ptr, checked((uint)bytes.Length), (IntPtr)(&handle)));
            }
            _active = new ZoneRegistration(handle);
            return _active;
        }
    }
    public static ZoneType<T> Register<T>() where T : struct, ZoneOverride
    {
        if (_active != null) return _active.Register<T>();
        var binding = BindTyped<T>();
        _ = binding.Schema;
        return binding;
    }
    internal static ZoneType<T> BindTyped<T>() where T : struct, ZoneOverride
    {
        ulong handle = BindHandle(T.Schema.TypeName);
        return new ZoneType<T>(handle, value => value.EncodeFields(), block => (T)T.DecodeFields(block), T.Schema);
    }
    public static ZoneType<ZoneFieldBlock> Bind(string typeName) =>
        new(BindHandle(typeName), block => block.Clone(), block => block.Clone());
    private static unsafe ulong BindHandle(string name)
    {
        Zones.Install();
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            ZoneNative.Check(NativeMethods.acacia_zone_registry_bind(
                (IntPtr)ptr, checked((uint)bytes.Length), (IntPtr)(&handle)));
        }
        return handle;
    }
    public static IReadOnlyList<ZoneSchema> Schemas
    {
        get
        {
            Zones.Install();
            byte[] bytes = ZoneNative.Read(NativeMethods.acacia_zone_registry_schemas);
            var schemas = (IReadOnlyList<object>)BinaryValueReader.DecodeValue(bytes);
            var decoded = schemas.Select(value => ZoneWire.Schema((IReadOnlyDictionary<string, object>)value));
            return Array.AsReadOnly(decoded.ToArray());
        }
    }
    public static unsafe void Unregister(string owner)
    {
        Zones.Install();
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(owner);
        fixed (byte* ptr = bytes)
            ZoneNative.Check(NativeMethods.acacia_zone_registry_unregister((IntPtr)ptr, checked((uint)bytes.Length)));
    }
    internal static void End(ZoneRegistration registration)
    {
        if (ReferenceEquals(_active, registration)) _active = null;
    }
}

public sealed class ZoneRegistration : IDisposable
{
    private ulong _handle;
    internal ZoneRegistration(ulong handle) { _handle = handle; }
    internal unsafe ZoneType<ZoneFieldBlock> RegisterSchema(ZoneSchema schema)
    {
        byte[] bytes = ZoneWire.EncodeSchema(schema);
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            ZoneNative.Check(NativeMethods.acacia_zone_registry_register(
                _handle, (IntPtr)ptr, checked((uint)bytes.Length), (IntPtr)(&handle)));
        }
        return new ZoneType<ZoneFieldBlock>(handle, block => block.Clone(), block => block.Clone(), schema);
    }
    internal void CompletedByHost() { _handle = 0; ZoneOverrideRegistry.End(this); }
    public unsafe ZoneType<T> Register<T>() where T : struct, ZoneOverride
    {
        if (_handle == 0) throw new ZoneError(ZoneErrorCode.StaleHandle, "Registration has ended.");
        var schema = T.Schema;
        byte[] bytes = ZoneWire.EncodeSchema(schema);
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            ZoneNative.Check(NativeMethods.acacia_zone_registry_register(
                _handle, (IntPtr)ptr, checked((uint)bytes.Length), (IntPtr)(&handle)));
        }
        return new ZoneType<T>(handle, value => value.EncodeFields(), block => (T)T.DecodeFields(block), schema);
    }
    public void Commit()
    {
        if (_handle == 0) throw new ZoneError(ZoneErrorCode.StaleHandle, "Registration has ended.");
        ulong handle = _handle; _handle = 0;
        ZoneOverrideRegistry.End(this);
        ZoneNative.Check(NativeMethods.acacia_zone_registry_commit_registration(handle));
    }
    public void Abort()
    {
        if (_handle == 0) return;
        ulong handle = _handle; _handle = 0;
        ZoneOverrideRegistry.End(this);
        ZoneNative.Check(NativeMethods.acacia_zone_registry_abort_registration(handle));
    }
    public void Dispose() => Abort();
}
