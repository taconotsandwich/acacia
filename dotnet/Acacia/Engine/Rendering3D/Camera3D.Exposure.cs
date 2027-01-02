#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Rendering3D;

public sealed partial class Camera3D
{
    /// <summary>
    /// The exposure this camera authors. <see cref="ResolveExposure"/> gives the one in effect inside its zones.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A value is not finite, a speed is negative, a percentage is outside 0 to 100, or the mode or metering is none of
    /// its choices.
    /// </exception>
    public ExposureSettings Exposure
    {
        get
        {
            unsafe
            {
                return ExposureSettings.FromNative(ReadNativeCamera());
            }
        }
        set
        {
            value.Validate(nameof(value));
            unsafe
            {
                var data = ReadNativeCamera();
                value.WriteTo(ref data);
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>
    /// The EV100 this camera renders at this frame, in the mode of its <see cref="Exposure"/>
    /// or the project's default one, with the zones it is in blended in, before the compensation.
    /// </summary>
    public float CurrentExposureEv100
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                float ev100;
                Camera3DException.ThrowIfFailed(
                    NativeMethods.acacia_camera3d_get_exposure_ev100(Entity, (nint)(&ev100)),
                    "failed to read the Camera3D exposure"
                );
                return ev100;
            }
        }
    }

    /// <summary>
    /// Returns this camera's exposure settings with overrides from <paramref name="query"/>
    /// blended in, or its authored exposure settings when <paramref name="query"/> is null.
    /// </summary>
    public ExposureSettings ResolveExposure(ZoneQuery? query = null)
    {
        if (query is not null)
            query.RequireLive();

        ExposureSettings settings = Exposure;
        if (query is null)
            return settings;

        try
        {
            using var binding = ZoneOverrideRegistry.BindTyped<Rendering3D.ExposureOverride>();
            var @base = Rendering3D.ExposureOverride.Inherit(
                settings.Ev100,
                settings.Compensation,
                settings.MinEv100,
                settings.MaxEv100
            );
            var resolved = query.Resolve(binding, @base);
            return settings with
            {
                Ev100 = resolved.Ev100.Value,
                Compensation = resolved.Compensation.Value,
                MinEv100 = resolved.MinEv100.Value,
                MaxEv100 = resolved.MaxEv100.Value,
            };
        }
        catch (ZoneException err) when (err.Error == ZoneErrorCode.UnknownType)
        {
            return settings;
        }
    }
}
