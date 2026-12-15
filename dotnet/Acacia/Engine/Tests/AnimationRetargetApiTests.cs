using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationRetargetApiTests
{
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ClipSourceWritesAnExplicitOptionalTypedMap(bool retargeted)
    {
        var clip = AssetRef<AnimationClipAsset>.From(new AssetId(Guid.Parse("12345678-1234-5678-9abc-123456789abc")));
        var map = AssetRef<RetargetMapAsset>.From(new AssetId(Guid.Parse("abcdef01-2345-6789-abcd-ef0123456789")));
        var source = new AnimationClipSource(clip, retargeted ? map : null);
        var graph = AnimationGraph.Create("Retargeted");
        var pose = graph.Clip(source);
        graph.Output(pose);
        var descriptor = graph.Build();
        Assert.Equal(source, Assert.IsType<AnimationClipNodeDescriptor>(Assert.Single(descriptor.Nodes)).Clip);

        using var reader = new BinaryReader(
            new MemoryStream(new AnimationGraphAsset { Descriptor = descriptor }.ToRuntimeBytes())
        );
        Assert.Equal("ACAG", System.Text.Encoding.ASCII.GetString(reader.ReadBytes(4)));
        _ = reader.ReadUInt16();
        Assert.Equal(0, reader.ReadUInt16());
        Assert.Equal(Guid.Empty, new Guid(reader.ReadBytes(16), bigEndian: true));
        Assert.Equal(0u, reader.ReadUInt32());
        Assert.Equal(0u, reader.ReadUInt32());
        Assert.Equal(1u, reader.ReadUInt32());
        Assert.Equal((byte)AnimationNodeKind.Clip, reader.ReadByte());
        Assert.Equal(pose.Id.Value, reader.ReadUInt32());
        Assert.Equal(clip.Id.Value, new Guid(reader.ReadBytes(16), bigEndian: true));
        Assert.Equal(retargeted, reader.ReadBoolean());
        if (retargeted)
            Assert.Equal(map.Id.Value, new Guid(reader.ReadBytes(16), bigEndian: true));
        Assert.False(reader.ReadBoolean());
        Assert.Equal(pose.Id.Value, reader.ReadUInt32());
        Assert.Equal(0u, reader.ReadUInt32());
        Assert.Equal(reader.BaseStream.Length, reader.BaseStream.Position);
    }

    [Fact]
    public void BlendSpacesRetainTypedMapsAndRejectAssignedEmptyMaps()
    {
        var clip = AssetRef<AnimationClipAsset>.From(AssetId.FromStableName("clip:test"));
        var map = AssetRef<RetargetMapAsset>.From(AssetId.FromStableName("map:test"));
        var source = new AnimationClipSource(clip, map);
        var graph = AnimationGraph.Create("BlendSpaces");
        var x = graph.Float("x");
        var y = graph.Float("y");
        graph.BlendSpace1D(x).Entry(0f, source).Build();
        graph.Output(graph.BlendSpace2D(x, y).Entry(System.Numerics.Vector2.Zero, source).Build());
        var descriptor = graph.Build();
        Assert.Equal(
            source,
            Assert.Single(Assert.IsType<AnimationBlendSpace1DNodeDescriptor>(descriptor.Nodes[0]).Entries).Clip
        );
        Assert.Equal(
            source,
            Assert.Single(Assert.IsType<AnimationBlendSpace2DNodeDescriptor>(descriptor.Nodes[1]).Entries).Clip
        );
        var invalid = new AnimationClipSource(clip, AssetRef<RetargetMapAsset>.Empty);
        Assert.Throws<ArgumentException>(() => graph.Clip(invalid));
        Assert.Throws<ArgumentException>(() => graph.BlendSpace1D(x).Entry(0f, invalid));
        Assert.Throws<ArgumentException>(() => graph.BlendSpace2D(x, y).Entry(System.Numerics.Vector2.Zero, invalid));
    }
}
