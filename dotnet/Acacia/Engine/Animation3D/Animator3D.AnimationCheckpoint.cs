#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

public sealed partial class Animator3D
{
    /// <summary>Request an owned checkpoint of the completed update, usable from normal script callbacks.</summary>
    public unsafe AnimationCheckpoint CaptureCheckpoint()
    {
        ulong handle;
        AnimationCheckpointException.ThrowIfFailed(
            NativeMethods.acacia_animator3d_capture_checkpoint(Entity, (nint)(&handle)),
            "Animation checkpoint capture failed"
        );
        return new AnimationCheckpoint(handle);
    }
}
