namespace Acacia.Engine;

public readonly partial struct InputDevice
{
    public string DisplayName(InputControlPath path) => InputNames.Read(
        NativeMethods.acacia_input_device_display_name(Id.Value, path.Id));
    public unsafe AssetRef<TextureAsset>? Glyph(InputControlPath path)
    {
        if (!Layout.IsValid) return null;
        FfiAssetRef glyph = default;
        return NativeMethods.acacia_input_device_glyph(Id.Value, path.Id, (IntPtr)(&glyph)) == 0
            ? null : AssetRef<TextureAsset>.From(glyph.ToGuid());
    }
}
