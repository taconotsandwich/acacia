namespace Acacia.Engine.Rendering3D;

public sealed partial class Camera3D
{
    /// <summary>
    /// Whether none of this camera's last rendered outputs needs another
    /// frame for temporal anti-aliasing or automatic exposure to settle.
    /// A camera with no rendered output has no outstanding work.
    /// </summary>
    public bool IsConverged
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                byte converged;
                Camera3DException.ThrowIfFailed(
                    NativeMethods.acacia_camera3d_get_convergence(Entity, (nint)(&converged)),
                    "failed to read the Camera3D convergence"
                );
                return converged != 0;
            }
        }
    }
}
