namespace Acacia.Engine.Zones;

internal sealed class ZoneRegistration : IDisposable
{
    private ulong _handle;

    internal ZoneRegistration(ulong handle)
    {
        _handle = handle;
    }

    internal unsafe ZoneType<SettingBlock> RegisterSchema(SettingSchema schema, ZoneResolveMode resolveMode)
    {
        byte[] bytes = ZoneWire.EncodeSchema(schema, resolveMode);
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            ZoneNative.Check(
                NativeMethods.acacia_zone_registry_register(
                    _handle,
                    (IntPtr)ptr,
                    checked((uint)bytes.Length),
                    (IntPtr)(&handle)
                )
            );
        }
        return new ZoneType<SettingBlock>(handle, block => block.Clone(), block => block.Clone(), schema, resolveMode);
    }

    internal void CompletedByHost()
    {
        _handle = 0;
        ZoneOverrideRegistry.End(this);
    }

    public unsafe ZoneType<T> Register<T>()
        where T : struct, IZoneOverride
    {
        if (_handle == 0)
            throw new ZoneException(ZoneErrorCode.StaleHandle, "Registration has ended.");
        var schema = ZoneException.Translate(() => T.Schema);
        var resolveMode = T.ResolveMode;
        byte[] bytes = ZoneWire.EncodeSchema(schema, resolveMode);
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            ZoneNative.Check(
                NativeMethods.acacia_zone_registry_register(
                    _handle,
                    (IntPtr)ptr,
                    checked((uint)bytes.Length),
                    (IntPtr)(&handle)
                )
            );
        }
        return new ZoneType<T>(
            handle,
            value => value.EncodeFields(),
            block => (T)T.DecodeFields(block),
            schema,
            resolveMode
        );
    }

    public void Commit()
    {
        if (_handle == 0)
            throw new ZoneException(ZoneErrorCode.StaleHandle, "Registration has ended.");
        ulong handle = _handle;
        _handle = 0;
        ZoneOverrideRegistry.End(this);
        ZoneNative.Check(NativeMethods.acacia_zone_registry_commit_registration(handle));
    }

    public void Abort()
    {
        if (_handle == 0)
            return;
        ulong handle = _handle;
        _handle = 0;
        ZoneOverrideRegistry.End(this);
        ZoneNative.Check(NativeMethods.acacia_zone_registry_abort_registration(handle));
    }

    public void Dispose() => Abort();
}
