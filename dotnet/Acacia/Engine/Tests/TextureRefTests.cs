using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public class TextureRefTests
{
    private static readonly AssetId SomeId = AssetId.FromUuid(new Guid("0b6f1a52-3c1d-4f7e-9a40-6d2e8c5b7a11"));

    [Fact]
    public void Empty_IsTheDefaultAndNamesNoKind()
    {
        Assert.Equal(default(TextureRef), TextureRef.Empty);
        Assert.True(TextureRef.Empty.IsEmpty);
        Assert.Null(TextureRef.Empty.Kind);
        Assert.Equal("TextureRef.Empty", TextureRef.Empty.ToString());
    }

    [Fact]
    public void AssetReferences_NameTheirKind_AndAnEmptyOneGivesEmpty()
    {
        TextureRef image = AssetRef<TextureAsset>.From(SomeId);
        TextureRef target = AssetRef<RenderTextureAsset>.From(SomeId);

        Assert.Equal(TextureKind.Texture, image.Kind);
        Assert.Equal(TextureKind.RenderTexture, target.Kind);
        Assert.False(image.IsEmpty);
        Assert.NotEqual(image, target);
        Assert.Equal(image, TextureRef.From(AssetRef<TextureAsset>.From(SomeId)));
        Assert.True(TextureRef.From(AssetRef<TextureAsset>.Empty).IsEmpty);
        Assert.True(TextureRef.From(AssetRef<RenderTextureAsset>.Empty).IsEmpty);
    }

    [Fact]
    public void NullOwners_GiveEmpty()
    {
        Assert.Equal(TextureRef.Empty, TextureRef.From((RuntimeTexture?)null));
        Assert.Equal(TextureRef.Empty, TextureRef.From((RuntimeRenderTexture?)null));
        TextureRef runtime = (RuntimeTexture?)null;
        TextureRef render = (RuntimeRenderTexture?)null;
        Assert.True(runtime.IsEmpty);
        Assert.True(render.IsEmpty);
    }

    [Fact]
    public void Owners_NameTheirHandle_AndKeepItAfterDisposal()
    {
        var runtime = RuntimeTexture.WrapBorrowed(0x0000_0001_0000_0007);
        var render = RuntimeRenderTexture.WrapBorrowed(0x0000_0001_0000_0007);
        TextureRef runtimeRef = runtime;
        TextureRef renderRef = render;

        Assert.Equal(TextureKind.RuntimeTexture, runtimeRef.Kind);
        Assert.Equal(TextureKind.RuntimeRenderTexture, renderRef.Kind);
        Assert.NotEqual(runtimeRef, renderRef);

        runtime.Dispose();
        render.Dispose();
        Assert.Equal(runtimeRef, TextureRef.From(runtime));
        Assert.Equal(renderRef, TextureRef.From(render));
    }

    [Fact]
    public unsafe void ToFfi_WritesTheKindByteAndOnlyThePayloadTheKindUses()
    {
        FfiTextureRef empty = TextureRef.Empty.ToFfi();
        FfiTextureRef image = TextureRef.From(AssetRef<TextureAsset>.From(SomeId)).ToFfi();
        FfiTextureRef target = TextureRef.From(AssetRef<RenderTextureAsset>.From(SomeId)).ToFfi();
        FfiTextureRef runtime = TextureRef.From(RuntimeTexture.WrapBorrowed(0x0000_0003_0000_0001)).ToFfi();
        FfiTextureRef render = TextureRef.From(RuntimeRenderTexture.WrapBorrowed(0x0000_0004_0000_0002)).ToFfi();

        Assert.Equal(32, sizeof(FfiTextureRef));
        Assert.Equal(((byte)0, 0UL), (empty.Kind, empty.Handle));
        Assert.Equal(((byte)1, 0UL), (image.Kind, image.Handle));
        Assert.Equal(((byte)2, 0UL), (target.Kind, target.Handle));
        Assert.Equal(((byte)3, 0x0000_0003_0000_0001UL), (runtime.Kind, runtime.Handle));
        Assert.Equal(((byte)4, 0x0000_0004_0000_0002UL), (render.Kind, render.Handle));

        byte[] expected = new byte[16];
        UuidConvert.ToBigEndian(SomeId.Value, expected);
        Assert.Equal(expected, new ReadOnlySpan<byte>(image.AssetId, 16).ToArray());
        Assert.Equal(expected, new ReadOnlySpan<byte>(target.AssetId, 16).ToArray());
        Assert.Equal(new byte[16], new ReadOnlySpan<byte>(empty.AssetId, 16).ToArray());
        Assert.Equal(new byte[16], new ReadOnlySpan<byte>(runtime.AssetId, 16).ToArray());
        Assert.Equal(new byte[16], new ReadOnlySpan<byte>(render.AssetId, 16).ToArray());
    }

    [Fact]
    public void FromFfi_ReadsBackWhatToFfiWrites()
    {
        TextureRef[] references =
        [
            TextureRef.Empty,
            AssetRef<TextureAsset>.From(SomeId),
            AssetRef<RenderTextureAsset>.From(SomeId),
            RuntimeTexture.WrapBorrowed(0x0000_0003_0000_0001),
            RuntimeRenderTexture.WrapBorrowed(0x0000_0004_0000_0002),
        ];

        foreach (TextureRef reference in references)
            Assert.Equal(reference, TextureRef.FromFfi(reference.ToFfi()));
    }

    [Fact]
    public void Equality_FollowsKindAndPayload()
    {
        TextureRef first = RuntimeTexture.WrapBorrowed(0x0000_0001_0000_0002);
        TextureRef same = RuntimeTexture.WrapBorrowed(0x0000_0001_0000_0002);
        TextureRef newer = RuntimeTexture.WrapBorrowed(0x0000_0002_0000_0002);

        Assert.True(first == same);
        Assert.False(first != same);
        Assert.Equal(first.GetHashCode(), same.GetHashCode());
        Assert.True(first != newer);
        Assert.False(first.Equals((object)newer));
        Assert.True(first.Equals((object)same));
        Assert.Equal("TextureRef(RuntimeTexture, 0x100000002)", first.ToString());
    }
}
