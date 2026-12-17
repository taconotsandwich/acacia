using Acacia.Engine.Curves;

namespace Acacia.Engine.Cameras;

internal static class CinemachineGuards
{
    private const float MaxFieldOfViewDegrees = 179f;

    internal const CameraChannel AllCameraChannels =
        CameraChannel.Default
        | CameraChannel.Channel01
        | CameraChannel.Channel02
        | CameraChannel.Channel03
        | CameraChannel.Channel04
        | CameraChannel.Channel05
        | CameraChannel.Channel06
        | CameraChannel.Channel07
        | CameraChannel.Channel08
        | CameraChannel.Channel09
        | CameraChannel.Channel10
        | CameraChannel.Channel11
        | CameraChannel.Channel12
        | CameraChannel.Channel13
        | CameraChannel.Channel14
        | CameraChannel.Channel15;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    internal static void RequireCameraState3D(in global::Acacia.Engine.Cameras3D.CameraState3D state, string name)
    {
        RuntimeReferenceGuards.RequireFinite(
            state.Position,
            $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.Position)}"
        );
        RuntimeReferenceGuards.RequireFinite(
            state.Rotation,
            $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.Rotation)}"
        );
        RequireFieldOfViewDegrees(
            state.FieldOfView,
            $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.FieldOfView)}"
        );
        RuntimeReferenceGuards.RequirePositive(
            state.NearClip,
            $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.NearClip)}"
        );
        RuntimeReferenceGuards.RequirePositive(
            state.FarClip,
            $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.FarClip)}"
        );
        if (state.FarClip <= state.NearClip)
        {
            throw new ArgumentOutOfRangeException(
                $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.FarClip)}",
                state.FarClip,
                $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.FarClip)} must be greater than {name}."
                    + $"{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.NearClip)}."
            );
        }
        RuntimeReferenceGuards.RequireFinite(
            state.Dutch,
            $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.Dutch)}"
        );
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    internal static void RequireCameraState2D(in global::Acacia.Engine.Cameras2D.CameraState2D state, string name)
    {
        RuntimeReferenceGuards.RequireFinite(
            state.Position,
            $"{name}.{nameof(global::Acacia.Engine.Cameras2D.CameraState2D.Position)}"
        );
        RuntimeReferenceGuards.RequireFinite(
            state.Rotation,
            $"{name}.{nameof(global::Acacia.Engine.Cameras2D.CameraState2D.Rotation)}"
        );
        RuntimeReferenceGuards.RequirePositive(
            state.Zoom,
            $"{name}.{nameof(global::Acacia.Engine.Cameras2D.CameraState2D.Zoom)}"
        );
        RuntimeReferenceGuards.RequireFiniteUnitColor(
            state.BackgroundColor,
            $"{name}.{nameof(global::Acacia.Engine.Cameras2D.CameraState2D.BackgroundColor)}"
        );
    }
#endif

    internal static float RequireFieldOfViewDegrees(float value, string name)
    {
        if (!float.IsFinite(value) || value <= 0f || value > MaxFieldOfViewDegrees)
            throw new ArgumentOutOfRangeException(
                name,
                value,
                $"{name} must be finite and in (0, {MaxFieldOfViewDegrees}]."
            );
        return value;
    }

    internal static float RequireBlendDuration(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static float RequireDeltaTime(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static float RequireInterpolationParameter(float value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireEase(Ease ease, string name)
    {
        if (!ease.IsValid)
        {
            throw new ArgumentOutOfRangeException(name, ease, $"{name} has invalid easing parameters.");
        }
    }

    internal static void RequireCameraChannel(CameraChannel channel, string name) =>
        EnumGuards.ThrowIfUndefinedFlags(channel, AllCameraChannels, name);

    internal static void RequireCandidateEntityIndex(ulong entityIndex, string name)
    {
        if (entityIndex == 0UL)
            throw new ArgumentOutOfRangeException(name, entityIndex, $"{name} must identify a virtual camera entity.");
    }
}
