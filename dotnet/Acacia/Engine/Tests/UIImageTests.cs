using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Serialization;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UIImageTests
{
    private static readonly AssetId SomeId = AssetId.FromUuid(new Guid("5d0c2b7e-91a4-4c63-8f1e-2a7b6c9d0e13"));

    [Fact]
    public void Empty_IsTheDefaultAndShowsNothing()
    {
        Assert.Equal(default(UIImage), UIImage.Empty);
        Assert.True(UIImage.Empty.IsEmpty);
        Assert.True(UIImage.Empty.Texture.IsEmpty);
        Assert.True(UIImage.Empty.Sprite.Id.IsEmpty);
        Assert.Equal("UIImage.Empty", UIImage.Empty.ToString());
    }

    [Fact]
    public void Textures_ConvertFromEveryReferenceAndOwner()
    {
        var runtime = RuntimeTexture.WrapBorrowed(0x0000_0001_0000_0007);
        var render = RuntimeRenderTexture.WrapBorrowed(0x0000_0001_0000_0008);

        UIImage fromAsset = AssetRef<TextureAsset>.From(SomeId);
        UIImage fromRenderAsset = AssetRef<RenderTextureAsset>.From(SomeId);
        UIImage fromRuntime = runtime;
        UIImage fromRender = render;
        UIImage fromReference = TextureRef.From(runtime);

        Assert.Equal(TextureRef.From(AssetRef<TextureAsset>.From(SomeId)), fromAsset.Texture);
        Assert.Equal(TextureRef.From(AssetRef<RenderTextureAsset>.From(SomeId)), fromRenderAsset.Texture);
        Assert.Equal(TextureRef.From(runtime), fromRuntime.Texture);
        Assert.Equal(TextureRef.From(render), fromRender.Texture);
        Assert.Equal(fromRuntime, fromReference);
        Assert.Equal(fromAsset, UIImage.From(AssetRef<TextureAsset>.From(SomeId)));
        Assert.Equal(fromRenderAsset, UIImage.From(AssetRef<RenderTextureAsset>.From(SomeId)));
        Assert.Equal(fromRuntime, UIImage.From(runtime));
        Assert.Equal(fromRender, UIImage.From(render));
        Assert.True(fromAsset.Sprite.Id.IsEmpty);
        Assert.False(fromAsset.IsEmpty);
        Assert.Equal("UIImage(TextureRef(RuntimeTexture, 0x100000007))", fromRuntime.ToString());
    }

    [Fact]
    public void EmptyReferencesAndNullOwners_GiveEmpty()
    {
        Assert.Equal(UIImage.Empty, UIImage.From(TextureRef.Empty));
        Assert.Equal(UIImage.Empty, UIImage.From(AssetRef<TextureAsset>.Empty));
        Assert.Equal(UIImage.Empty, UIImage.From(AssetRef<RenderTextureAsset>.Empty));
        Assert.Equal(UIImage.Empty, UIImage.From((RuntimeTexture?)null));
        Assert.Equal(UIImage.Empty, UIImage.From((RuntimeRenderTexture?)null));
        Assert.Equal(UIImage.Empty, UIImage.From(AssetRef<SpriteAsset>.Empty));
    }

    [Fact]
    public void ASprite_NamesItsAssetAndNoTexture()
    {
        UIImage sprite = AssetRef<SpriteAsset>.From(SomeId);

        Assert.Equal(SomeId, sprite.Sprite.Id);
        Assert.True(sprite.Texture.IsEmpty);
        Assert.False(sprite.IsEmpty);
        Assert.Equal(sprite, UIImage.From(AssetRef<SpriteAsset>.From(SomeId)));
        Assert.NotEqual(sprite, UIImage.From(AssetRef<TextureAsset>.From(SomeId)));
        Assert.Equal($"UIImage(Sprite, {SomeId})", sprite.ToString());
    }

    [Fact]
    public void Equality_FollowsTheTextureAndTheSprite()
    {
        UIImage first = RuntimeTexture.WrapBorrowed(0x0000_0001_0000_0002);
        UIImage same = RuntimeTexture.WrapBorrowed(0x0000_0001_0000_0002);
        UIImage other = RuntimeRenderTexture.WrapBorrowed(0x0000_0001_0000_0002);

        Assert.True(first == same);
        Assert.False(first != same);
        Assert.Equal(first.GetHashCode(), same.GetHashCode());
        Assert.True(first != other);
        Assert.True(first.Equals((object)same));
        Assert.False(first.Equals((object)other));
    }

    [Fact]
    public unsafe void ToFfi_WritesTheSpriteIdOrTheTexture_AndFromFfiReadsItBack()
    {
        UIImage[] images =
        [
            UIImage.Empty,
            AssetRef<TextureAsset>.From(SomeId),
            AssetRef<RenderTextureAsset>.From(SomeId),
            RuntimeTexture.WrapBorrowed(0x0000_0003_0000_0001),
            RuntimeRenderTexture.WrapBorrowed(0x0000_0004_0000_0002),
            AssetRef<SpriteAsset>.From(SomeId),
        ];
        foreach (UIImage image in images)
            Assert.Equal(image, UIImage.FromFfi(image.ToFfi()));

        FfiUIImage sprite = UIImage.From(AssetRef<SpriteAsset>.From(SomeId)).ToFfi();
        FfiUIImage texture = UIImage.From(AssetRef<TextureAsset>.From(SomeId)).ToFfi();
        byte[] expected = new byte[16];
        UuidConvert.ToBigEndian(SomeId.Value, expected);

        Assert.Equal(48, sizeof(FfiUIImage));
        Assert.Equal(expected, new ReadOnlySpan<byte>(sprite.Sprite, 16).ToArray());
        Assert.Equal((byte)0, sprite.Texture.Kind);
        Assert.Equal(new byte[16], new ReadOnlySpan<byte>(texture.Sprite, 16).ToArray());
        Assert.Equal((byte)1, texture.Texture.Kind);
    }

    [Fact]
    public void Element_ReadsAndWritesItsImage()
    {
        var image = typeof(Element).GetProperty(nameof(Element.Image))!;

        Assert.Equal(typeof(UIImage), image.PropertyType);
        Assert.True(image.CanRead);
        Assert.True(image.CanWrite);
    }
}
