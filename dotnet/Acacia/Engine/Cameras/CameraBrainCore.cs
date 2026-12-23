namespace Acacia.Engine.Cameras;

/// <summary>
/// Shared candidate resolution, channel matching, and exponential damping helpers.
/// </summary>
internal static class CameraBrainCore
{
    internal static bool TryDampingAlpha(float deltaTime, float damping, out float alpha)
    {
        RuntimeReferenceGuards.RequireFinite(deltaTime, nameof(deltaTime));
        RuntimeReferenceGuards.RequireFinite(damping, nameof(damping));
        if (deltaTime < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(deltaTime), deltaTime, "Delta time must be non-negative.");
        if (damping < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(damping), damping, "Damping must be non-negative.");

        if (damping == 0.0f)
        {
            alpha = 1.0f;
            return false;
        }

        alpha = 1.0f - MathF.Exp(-damping * deltaTime);
        return true;
    }

    internal static bool ChannelMatches(CameraChannel output, CameraChannel mask)
    {
        CinemachineGuards.RequireCameraChannel(output, nameof(output));
        CinemachineGuards.RequireCameraChannel(mask, nameof(mask));
        return output.Overlaps(mask);
    }
}
