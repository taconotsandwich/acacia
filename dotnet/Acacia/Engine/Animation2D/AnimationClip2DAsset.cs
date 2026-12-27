#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

/// <summary>An immutable 2D skeletal animation clip asset.</summary>
[AssetCatalogType("acacia.animation2d.animationclip2d")]
public sealed class AnimationClip2DAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AnimationClip2DAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Duration of this clip in seconds.</summary>
    public unsafe float Duration
    {
        get
        {
            byte* idBytes = stackalloc byte[16];
            UuidConvert.ToBigEndian(Id.Value, new Span<byte>(idBytes, 16));
            float duration = 0f;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animation_clip2d_duration((IntPtr)idBytes, (IntPtr)(&duration)),
                "AnimationClip2D duration read failed"
            );
            AnimationGuards.RequireFinite(duration, nameof(Duration));
            return duration;
        }
    }
}
