using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The wire forms of the engine types messages and RPCs send. The fixtures are
/// authored by the Rust suite
/// (<c>crates/acacia-net/tests/integration/net_core/codec.rs</c>) from
/// <c>Option&lt;NetworkEntityId&gt;</c>, <c>AssetId</c>, <c>uuid::Uuid</c> and
/// fixed arrays of <c>u8</c>, <c>i32</c> and <c>f32</c>, so the engine and
/// framework value types read and write the bytes their Rust mirrors do.
/// </summary>
public partial class NetworkingWireFormTests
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
    public void ValueTypesMatchTheRustFixture()
    {
        var transform = Matrix4x4.CreateTranslation(5f, 6f, 7f);
        var writer = new PostcardWriter(160);
        writer.WriteGuid(IconId.Value);
        writer.WriteSeqLen(1);
        writer.WriteGuid(Guid.Empty);
        writer.WriteColor32(new Color32(255, 128, 0, 64));
        writer.WriteVector2Int(new Vector2Int(-1, 2));
        writer.WriteVector3Int(new Vector3Int(3, -4, 70_000));
        writer.WriteRect(new Rect(0.5f, -1f, 2f, 3f));
        writer.WriteRectInt(new RectInt(new Vector2Int(-2, 5), new Vector2Int(3, 4)));
        writer.WriteMatrix4x4(transform);

        byte[] fixture = SerializationFixtures.AssertShared("net/value_types.bin", writer.ToArray());

        var reader = new PostcardReader(fixture);
        Assert.Equal(IconId.Value, reader.ReadGuid());
        Assert.Equal(1, reader.ReadSeqLen());
        Assert.Equal(Guid.Empty, reader.ReadGuid());
        Assert.Equal(new Color32(255, 128, 0, 64), reader.ReadColor32());
        Assert.Equal(new Vector2Int(-1, 2), reader.ReadVector2Int());
        Assert.Equal(new Vector3Int(3, -4, 70_000), reader.ReadVector3Int());
        Assert.Equal(new Rect(0.5f, -1f, 2f, 3f), reader.ReadRect());
        Assert.Equal(new RectInt(new Vector2Int(-2, 5), new Vector2Int(3, 4)), reader.ReadRectInt());
        Assert.Equal(transform, reader.ReadMatrix4x4());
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

        static void Cells(byte[] bytes) => new PostcardReader(bytes).ReadRectInt();
        var cells = new PostcardWriter(16);
        cells.WriteI32(0);
        cells.WriteI32(0);
        cells.WriteI32(-1);
        cells.WriteI32(1);
        byte[] negativeSize = cells.ToArray();
        Assert.Throws<ArgumentOutOfRangeException>(() => Cells(negativeSize));
    }
}
