#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

public sealed partial class Animator3D
{
    /// <summary>
    /// Who sets <see cref="LodLevel"/>. In <see cref="AnimationLodMode.View"/> the lowest
    /// render LOD among the animator's visible meshes sets it once per frame.
    /// </summary>
    public AnimationLodMode LodMode
    {
        get
        {
            unsafe
            {
                byte result;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_lod_mode(Entity, (nint)(&result)),
                    "Animation LOD mode read failed"
                );
                var mode = (AnimationLodMode)result;
                EnumGuards.ThrowIfUndefined(mode, nameof(LodMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_set_lod_mode(Entity, (byte)value),
                "Animation LOD mode write failed"
            );
        }
    }

    /// <summary>
    /// The bone LOD level; 0 evaluates every bone. Setting it also sets
    /// <see cref="LodMode"/> to <see cref="AnimationLodMode.Manual"/>.
    /// </summary>
    public byte LodLevel
    {
        get
        {
            unsafe
            {
                byte result;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_lod_level(Entity, (nint)(&result)),
                    "Animation LOD level read failed"
                );
                return result;
            }
        }
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_set_lod_level(Entity, value),
                "Animation LOD level write failed"
            );
    }
}
