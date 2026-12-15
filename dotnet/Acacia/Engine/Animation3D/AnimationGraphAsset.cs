#nullable enable

namespace Acacia.Engine.Animation3D;

[AssetCatalogType("acacia.animation3d.animationgraph")]
public sealed class AnimationGraphAsset : Asset
{
    public AnimationGraphDescriptor? Descriptor { get; set; }

    public byte[] ToRuntimeBytes()
    {
        if (Descriptor == null)
            throw new InvalidOperationException("Animation graph asset has no descriptor.");
        return AnimationGraphBinary.Write(Descriptor);
    }
}
