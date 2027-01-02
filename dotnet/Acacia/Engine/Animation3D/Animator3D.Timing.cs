#nullable enable
using Acacia.Engine.Animation;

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
                    NativeMethods.acacia_animator3d_get_update_mode(Entity, (nint)(&result)),
                    "Animation update mode read failed"
                );
                var mode = (AnimationUpdateMode)result;
                EnumGuards.ThrowIfUndefined(mode, nameof(UpdateMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_set_update_mode(Entity, (byte)value),
                "Animation update mode write failed"
            );
        }
    }

    /// <summary>The clock that drives this animator, <see cref="ClockId.Game"/> by default.</summary>
    public unsafe ClockId Clock
    {
        get =>
            new(
                ClockNameCodec.ReadClockName(
                    (ptr, cap, len) => NativeMethods.acacia_animator3d_get_clock(Entity, ptr, cap, len),
                    status => ThrowIfFailed(status, "Animation clock read failed")
                )
            );
        set =>
            ClockNameCodec.WriteClockName(
                value.ToString(),
                allowEmpty: false,
                (ptr, len) => NativeMethods.acacia_animator3d_set_clock(Entity, ptr, len),
                status => ThrowIfFailed(status, "Animation clock write failed")
            );
    }
}
