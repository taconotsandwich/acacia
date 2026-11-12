using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The wire forms of the engine types messages and RPCs send. The fixture is
/// authored by the Rust suite
/// (<c>crates/acacia-net/tests/integration/net_core/codec.rs</c>) from
/// <c>Option&lt;NetworkEntityId&gt;</c>, <c>AssetId</c> and <c>[f32; 4]</c>,
/// so an <see cref="EntityRef"/>, an <see cref="AssetRef{T}"/> and a
/// <see cref="Color"/> read and write the bytes their Rust mirrors do.
/// </summary>
public class NetworkingWireFormTests
{
    private static readonly AssetId IconId = new(Guid.Parse("5f0c1e2d-3b4a-4c5d-8e6f-708192a3b4c5"));

    [Fact]
    public void EngineReferenceTypesMatchTheRustFixture()
    {
        var writer = new PostcardWriter(96);
        writer.WriteNetworkEntityId(42);
        writer.WriteEntityRef(default);
        writer.WriteSeqLen(2);
        writer.WriteNetworkEntityId(300);
        writer.WriteNetworkEntityId(0);
        writer.WriteAssetId(IconId);
        writer.WriteAssetId(AssetId.Empty);
        writer.WriteSeqLen(1);
        writer.WriteAssetId(IconId);
        writer.WriteColor(new Color(1f, 0.5f, 0.25f, 1f));
        writer.WriteSeqLen(1);
        writer.WriteColor(Color.Clear);

        byte[] fixture = SerializationFixtures.AssertShared("net/engine_references.bin", writer.ToArray());

        var reader = new PostcardReader(fixture);
        Assert.Equal(42UL, reader.ReadNetworkEntityId());
        Assert.Equal(default, reader.ReadEntityRef());
        Assert.Equal(2, reader.ReadSeqLen());
        Assert.Equal(300UL, reader.ReadNetworkEntityId());
        Assert.Equal(0UL, reader.ReadNetworkEntityId());
        Assert.Equal(IconId, reader.ReadAssetId());
        Assert.Equal(AssetId.Empty, reader.ReadAssetId());
        Assert.Equal(1, reader.ReadSeqLen());
        Assert.Equal(IconId, reader.ReadAssetId());
        Assert.Equal(new Color(1f, 0.5f, 0.25f, 1f), reader.ReadColor());
        Assert.Equal(1, reader.ReadSeqLen());
        Assert.Equal(Color.Clear, reader.ReadColor());
        Assert.True(reader.IsExhausted);
    }

    [Fact]
    public void MalformedEngineReferencesAreRejected()
    {
        static void EntityId(byte[] bytes) => new PostcardReader(bytes).ReadNetworkEntityId();
        static void Asset(byte[] bytes) => new PostcardReader(bytes).ReadAssetId();
        static void Tint(byte[] bytes) => new PostcardReader(bytes).ReadColor();

        var zeroId = Assert.Throws<InvalidOperationException>(() => EntityId(new byte[] { 0x01, 0x00 }));
        Assert.Contains("network id 0", zeroId.Message, StringComparison.Ordinal);
        var shortAsset = Assert.Throws<InvalidOperationException>(() => Asset(new byte[] { 0x0F }));
        Assert.Contains("16 bytes", shortAsset.Message, StringComparison.Ordinal);

        var color = new PostcardWriter(16);
        color.WriteF32(2f);
        color.WriteF32(0f);
        color.WriteF32(0f);
        color.WriteF32(1f);
        byte[] outOfRange = color.ToArray();
        Assert.Throws<ArgumentOutOfRangeException>(() => Tint(outOfRange));
    }
}
