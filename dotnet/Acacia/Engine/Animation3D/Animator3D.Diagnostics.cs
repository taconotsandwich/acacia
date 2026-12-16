#nullable enable
namespace Acacia.Engine.Animation3D;

public sealed partial class Animator3D
{
    /// <summary>Opt into runtime capture. Disabled animators incur no diagnostic capture work.</summary>
    internal void SetDiagnosticsEnabled(bool enabled, int candidateCount = 8)
    {
        if ((uint)candidateCount > 256)
            throw new ArgumentOutOfRangeException(nameof(candidateCount));
        AnimationRuntime.Check(
            NativeMethods.acacia_animator3d_configure_diagnostics(Entity.Inner, enabled ? candidateCount : -1)
        );
    }

    /// <summary>
    /// Copy the last captured evaluation, or null before capture or when disabled. Allocates only on request.
    /// </summary>
    internal unsafe AnimatorDiagnosticsSnapshot? GetDiagnostics()
    {
        int probe = NativeMethods.acacia_animator3d_diagnostics(Entity.Inner, 0, 0);
        if (probe == int.MinValue)
            throw new InvalidOperationException(NativeErrors.Describe("Animation diagnostics unavailable"));
        if (probe == 0)
            return null;
        if (probe > 0)
            throw new InvalidDataException("Invalid animation diagnostics probe.");
        byte[] bytes = new byte[-probe];
        int written;
        fixed (byte* pointer = bytes)
            written = NativeMethods.acacia_animator3d_diagnostics(Entity.Inner, (nint)pointer, bytes.Length);
        if (written != bytes.Length)
            throw new InvalidOperationException("Animation diagnostics changed while being copied.");
        return AnimatorDiagnosticsSnapshot.Parse(bytes);
    }
}
