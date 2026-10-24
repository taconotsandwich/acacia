namespace Acacia.Engine;

public abstract class InputDeviceProvider
{
    protected internal abstract void Start(InputProviderContext context);
    protected internal virtual void Stop() { }
    protected internal virtual void Poll() { }
    protected internal virtual string? DisplayName(InputDevice device, InputControlPath control) => null;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
    protected internal virtual AssetRef<TextureAsset>? Glyph(InputDevice device, InputControlPath control) => null;
#endif
    protected internal virtual void Rumble(InputDevice device, in RumbleEffect effect) { }
    protected internal virtual InputResolution Resolution => InputResolution.Bindings;
    protected internal virtual void ActiveMapsChanged(InputUser user, IReadOnlyList<InputActionMap> maps) { }
    protected internal virtual bool OpenBindingPanel(InputUser user) => false;
}

public enum InputResolution : byte { Bindings, Actions }

public readonly record struct InputDeviceDescription(
    InputDeviceLayout Layout, string Name, PlatformUserId PlatformUser = default);
public readonly record struct RumbleEffect(float LowFrequency, float HighFrequency, TimeSpan Duration);
