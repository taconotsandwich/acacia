using System.ComponentModel;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Zones;

public static class ZoneOverrideRegistry
{
    [ThreadStatic]
    private static ZoneRegistration? _active;

    internal static ZoneRegistration BeginRegistration(string owner)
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
                ZoneNative.Check(
                    NativeMethods.acacia_zone_registry_begin_registration(
                        (IntPtr)ptr,
                        checked((uint)bytes.Length),
                        (IntPtr)(&handle)
                    )
                );
            }
            _active = new ZoneRegistration(handle);
            return _active;
        }
    }

    public static ZoneType<T> Register<T>()
        where T : struct, IZoneOverride
    {
        if (_active != null)
            return _active.Register<T>();
        var binding = BindTyped<T>();
        _ = binding.Schema;
        return binding;
    }

    internal static ZoneType<T> BindTyped<T>()
        where T : struct, IZoneOverride
    {
        var schema = ZoneError.Translate(() => T.Schema);
        ulong handle = BindHandle(schema.TypeName);
        return new ZoneType<T>(
            handle,
            value => value.EncodeFields(),
            block => (T)T.DecodeFields(block),
            schema,
            T.ResolveMode
        );
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static ZoneType<SettingBlock> Bind(string typeName) =>
        new(BindHandle(typeName), block => block.Clone(), block => block.Clone());

    private static unsafe ulong BindHandle(string name)
    {
        Zones.Install();
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            ZoneNative.Check(
                NativeMethods.acacia_zone_registry_bind((IntPtr)ptr, checked((uint)bytes.Length), (IntPtr)(&handle))
            );
        }
        return handle;
    }

    public static IReadOnlyList<(SettingSchema Schema, ZoneResolveMode ResolveMode)> Schemas
    {
        get
        {
            Zones.Install();
            byte[] bytes = ZoneNative.Read(NativeMethods.acacia_zone_registry_schemas);
            var schemas = (IReadOnlyList<object>)BinaryValueReader.DecodeValue(bytes);
            var decoded = schemas.Select(value =>
                ZoneError.Translate(() => ZoneWire.Schema((IReadOnlyDictionary<string, object>)value))
            );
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
        if (ReferenceEquals(_active, registration))
            _active = null;
    }
}
