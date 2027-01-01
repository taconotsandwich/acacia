namespace Acacia.Engine.Cameras;

/// <summary>
/// Shared candidate resolution, channel matching, and exponential damping helpers.
/// </summary>
internal static class CameraBrainCore
{
    /// <summary>
    /// The share of the way to a target one frame closes, for a <paramref name="damping"/> time constant in seconds.
    /// Returns false for no damping, which closes all of it.
    /// </summary>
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

        alpha = 1.0f - MathF.Exp(-deltaTime / damping);
        return true;
    }

    internal static bool ChannelMatches(CameraChannel output, CameraChannel mask)
    {
        CinemachineGuards.RequireCameraChannel(output, nameof(output));
        CinemachineGuards.RequireCameraChannel(mask, nameof(mask));
        return output.Overlaps(mask);
    }
}
