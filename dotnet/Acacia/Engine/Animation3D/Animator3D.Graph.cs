#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation3D;

public sealed partial class Animator3D
{
    /// <summary>
    /// Animation graph bound to this animator. Setting it rebinds the animator
    /// and resets runtime graph state so the new graph starts from its defaults.
    /// </summary>
    /// <remarks>
    /// The graph id is resolved through the world's AssetServer, so callers do
    /// not need to pre-load the graph. An animator with no graph bound reads
    /// back <see cref="AssetRef{T}.Empty"/>.
    /// </remarks>
    public AssetRef<AnimationGraph3DAsset> GraphInstance
    {
        get
        {
            unsafe
            {
                byte* idBytes = stackalloc byte[16];
                StatusCode status = NativeMethods.acacia_animator3d_graph(Entity, (IntPtr)idBytes);
                ThrowIfFailed(status, "Animation graph read failed");
                Guid id = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16));
                return id == Guid.Empty
                    ? AssetRef<AnimationGraph3DAsset>.Empty
                    : AssetRef<AnimationGraph3DAsset>.From(id);
            }
        }
        set
        {
            if (value.IsEmpty)
                throw new ArgumentException("Animation graph reference must not be empty.", nameof(value));
            unsafe
            {
                byte* idBytes = stackalloc byte[16];
                UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(idBytes, 16));
                StatusCode status = NativeMethods.acacia_animator3d_set_graph(Entity, (IntPtr)idBytes);
                GraphInstanceException.ThrowIfFailed(status, "Animation graph write failed");
            }
        }
    }
}
