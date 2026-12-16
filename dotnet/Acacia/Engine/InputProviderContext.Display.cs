namespace Acacia.Engine;

internal sealed partial class InputProviderContext
{
    internal unsafe void RefreshDisplay(InputDeviceProvider provider)
    {
        var snapshot = _snapshot;
        foreach (var state in snapshot)
        {
            foreach (var control in state.Controls)
            {
                if (!Owns(state.Device))
                    break;
                string? label = provider.DisplayName(state.Device, control.Path);
                if (!Owns(state.Device))
                    break;
                Guid? glyph = null;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
                var providerGlyph = provider.Glyph(state.Device, control.Path);
                if (!Owns(state.Device))
                    break;
                if (providerGlyph is { IsEmpty: false } asset)
                    glyph = asset.Id.Value;
#endif
                if (state.Display.TryGetValue(control.Path, out var old) && old == (label, glyph))
                    continue;
                byte[]? bytes = label == null ? null : RuntimeReferenceGuards.StrictUtf8.GetBytes(label + "\0");
                FfiAssetRef nativeGlyph = glyph is { } id ? FfiAssetRef.FromGuid(id) : default;
                fixed (byte* ptr = bytes)
                    Check(
                        NativeMethods.acacia_input_provider_display(
                            _handle,
                            state.Device.Id.Value,
                            control.Path.Id,
                            (IntPtr)ptr,
                            bytes == null ? 0 : bytes.Length - 1,
                            glyph.HasValue ? (IntPtr)(&nativeGlyph) : IntPtr.Zero
                        )
                    );
                state.Display[control.Path] = (label, glyph);
            }
        }
    }

    internal unsafe void DispatchRumbles(InputDeviceProvider provider)
    {
        var snapshot = _snapshot;
        foreach (var state in snapshot)
        {
            InputProviderRumble value;
            while (
                Owns(state.Device)
                && NativeMethods.acacia_input_provider_take_rumble(_handle, state.Device.Id.Value, (IntPtr)(&value))
                    != 0
            )
                provider.Rumble(state.Device, new(value.Low, value.High, TimeSpan.FromSeconds(value.Duration)));
        }
    }

    internal void StopRumbles(InputDeviceProvider provider)
    {
        var snapshot = _snapshot;
        foreach (var state in snapshot)
            if (Owns(state.Device))
                provider.Rumble(state.Device, default);
    }
}
