using Acacia.Engine.Curves;

namespace Acacia.Engine.Cameras;

internal static class CinemachineGuards
{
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
        RuntimeReferenceGuards.RequireFinite(
            state.Dutch,
            $"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.Dutch)}"
        );
        state.Lens.Validate($"{name}.{nameof(global::Acacia.Engine.Cameras3D.CameraState3D.Lens)}");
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
    }
#endif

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

    internal static void RequireCameraChannel(CameraChannel channel, string name)
    {
        if (channel.Value == 0 || (channel.Value & ~CameraChannel.All.Value) != 0)
            throw new ArgumentOutOfRangeException(name, channel, $"Unknown {nameof(CameraChannel)} value.");
    }

    internal static void RequireCandidateCamera(Entity camera, string name)
    {
        if (camera == default)
            throw new ArgumentOutOfRangeException(name, camera, $"{name} must identify a virtual camera entity.");
    }
}
