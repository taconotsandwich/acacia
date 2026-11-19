#nullable enable
namespace Acacia.Engine.Animation3D;

public sealed partial class Animator3D
{
    /// <summary>The simulation clock that advances this animator. Redraws never advance playback.</summary>
    public AnimationUpdateMode UpdateMode
    {
        get
        {
            unsafe
            {
                byte result;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_update_mode(Entity.Inner, (nint)(&result)),
                    "Animation update mode read failed");
                var mode = (AnimationUpdateMode)result;
                EnumGuards.ThrowIfUndefined(mode, nameof(UpdateMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_set_update_mode(Entity.Inner, (byte)value),
                "Animation update mode write failed");
        }
    }
}
