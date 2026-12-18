using Acacia.Engine.Rendering;

namespace Acacia.Engine.Input;

public readonly partial struct InputDevice : IEquatable<InputDevice>
{
    internal InputDevice(uint id, InputDeviceLayout layout, string name, PlatformUserId platformUser)
    {
        Id = new(id);
        Layout = layout;
        Name = name;
        PlatformUser = platformUser;
    }

    public InputDeviceId Id { get; }
    public InputDeviceLayout Layout { get; }

    public bool Is(InputDeviceLayout layout) => Layout.Is(layout);

    public string Name { get; }
    public PlatformUserId PlatformUser { get; }
    public bool IsConnected => Layout.IsValid && NativeMethods.acacia_input_device_connected(Id.Value) != 0;

    public bool TryGetUser(out InputUser user)
    {
        int index = Layout.IsValid ? NativeMethods.acacia_input_device_user(Id.Value) : -1;
        user = index >= 0 ? new(index) : default;
        return index >= 0;
    }

    public IReadOnlyList<InputControl> Controls =>
        Layout.IsValid ? Input.ReadDeviceControls(this) : Array.Empty<InputControl>();

    public bool Equals(InputDevice other) => Id == other.Id && Layout.IsValid == other.Layout.IsValid;

    public override bool Equals(object? other) => other is InputDevice device && Equals(device);

    public override int GetHashCode() => HashCode.Combine(Id, Layout.IsValid);

    public static bool operator ==(InputDevice a, InputDevice b) => a.Equals(b);

    public static bool operator !=(InputDevice a, InputDevice b) => !a.Equals(b);

    public string DisplayName(InputControlPath path) =>
        InputNames.Read(NativeMethods.acacia_input_device_display_name(Id.Value, path.Id));

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
    public unsafe AssetRef<TextureAsset>? Glyph(InputControlPath path)
    {
        if (!Layout.IsValid)
            return null;
        FfiAssetRef glyph = default;
        return NativeMethods.acacia_input_device_glyph(Id.Value, path.Id, (IntPtr)(&glyph)) == 0
            ? null
            : AssetRef<TextureAsset>.From(glyph.ToGuid());
    }
#endif
}
