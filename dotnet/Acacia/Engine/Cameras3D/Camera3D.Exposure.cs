#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Cameras3D;

public sealed partial class Camera3D
{
    /// <summary>The EV100 this camera exposes at in Fixed mode, and starts from in Automatic mode.</summary>
    public float ExposureEv100
    {
        get { unsafe { return ReadNativeCamera().ExposureEv100; } }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureEv100 = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>Stops added to the exposure in every mode. Positive values brighten the image.</summary>
    public float ExposureCompensation
    {
        get { unsafe { return ReadNativeCamera().ExposureCompensation; } }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureCompensation = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>
    /// How this camera exposes its image: at <see cref="ExposureEv100"/> when Fixed, from what
    /// it measured in the frames before when Automatic, or from the lens aperture,
    /// <see cref="ShutterTime"/> and <see cref="Iso"/> when Physical. Null takes the project's
    /// <see cref="AcaciaRenderPipelineAsset.DefaultCamera3DExposureMode"/>.
    /// </summary>
    public global::Acacia.Engine.ExposureMode? ExposureMode
    {
        get
        {
            unsafe
            {
                var data = ReadNativeCamera();
                return data.HasExposureMode != 0 ? data.ExposureMode : null;
            }
        }
        set
        {
            if (value is { } mode)
                EnumGuards.ThrowIfUndefined(mode, nameof(value));
            unsafe
            {
                var data = ReadNativeCamera();
                data.ExposureMode = value ?? default;
                data.HasExposureMode = value.HasValue ? (byte)1 : (byte)0;
                WriteNativeCamera(data);
            }
        }
    }

    /// <summary>The darkest EV100 Automatic exposure goes to.</summary>
    public float ExposureMinEv100
    {
        get { unsafe { return ReadNativeCamera().ExposureMinEv100; } }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureMinEv100 = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>The brightest EV100 Automatic exposure goes to.</summary>
    public float ExposureMaxEv100
    {
        get { unsafe { return ReadNativeCamera().ExposureMaxEv100; } }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureMaxEv100 = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>
    /// How fast Automatic exposure follows a view that gets brighter: the share of the way it
    /// closes each second is 1 - e^-speed.
    /// </summary>
    public float ExposureDarkToLightSpeed
    {
        get { unsafe { return ReadNativeCamera().ExposureDarkToLightSpeed; } }
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureDarkToLightSpeed = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>How fast Automatic exposure follows a view that gets darker, as <see cref="ExposureDarkToLightSpeed"/>.</summary>
    public float ExposureLightToDarkSpeed
    {
        get { unsafe { return ReadNativeCamera().ExposureLightToDarkSpeed; } }
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureLightToDarkSpeed = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>Which part of the view Automatic exposure meters.</summary>
    public ExposureMetering ExposureMetering
    {
        get { unsafe { return ReadNativeCamera().ExposureMetering; } }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureMetering = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>The share of the darkest points Automatic exposure leaves out of its average, in percent.</summary>
    public float ExposureLowPercent
    {
        get { unsafe { return ReadNativeCamera().ExposureLowPercent; } }
        set
        {
            RequirePercent(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureLowPercent = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>
    /// The share of the points, counted from the darkest, that Automatic exposure averages up
    /// to, in percent; the brighter rest is left out.
    /// </summary>
    public float ExposureHighPercent
    {
        get { unsafe { return ReadNativeCamera().ExposureHighPercent; } }
        set
        {
            RequirePercent(value, nameof(value));
            unsafe { var data = ReadNativeCamera(); data.ExposureHighPercent = value; WriteNativeCamera(data); }
        }
    }

    /// <summary>
    /// The EV100 this camera renders at this frame, in its own <see cref="ExposureMode"/> or the
    /// project's default one, with the zones it is in blended in, before
    /// <see cref="ExposureCompensation"/>.
    /// </summary>
    public float CurrentExposureEv100
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                float ev100;
                ThrowIfFailed(
                    NativeMethods.acacia_camera3d_get_exposure_ev100(Entity.Inner, (nint)(&ev100)),
                    "failed to read the Camera3D exposure");
                return ev100;
            }
        }
    }

    private static void RequirePercent(float value, string name)
    {
        if (!float.IsFinite(value) || value < 0f || value > 100f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and in [0, 100].");
    }
}
