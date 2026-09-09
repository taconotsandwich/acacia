#nullable enable
namespace Acacia.Engine.Animation3D;

public readonly record struct AnimationClipSource(
    AssetRef<AnimationClip3DAsset> Clip,
    AssetRef<RetargetMapAsset>? RetargetMap = null)
{
    public static implicit operator AnimationClipSource(AssetRef<AnimationClip3DAsset> clip) => new(clip);

    internal void Validate(string parameterName)
    {
        if (Clip.IsEmpty)
            throw new ArgumentException("Clip reference must not be empty.", parameterName);
        if (RetargetMap is { IsEmpty: true })
            throw new ArgumentException("An assigned retarget map must not be empty.", parameterName);
    }
}

[AssetCatalogType("acacia.animation3d.retargetmap")]
public sealed class RetargetMapAsset : Asset;
