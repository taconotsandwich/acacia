using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationSoftReachTests
{
    [Theory]
    [InlineData(-0.01f)]
    [InlineData(1.01f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void InvalidFractionsAreRejectedByTheBuilderAndBinaryWriter(float fraction)
    {
        var graph = AnimationGraph3D.Create("SoftReach");
        var target = graph.Vector3("target");
        var weight = graph.Float("weight", 1f);
        var source = graph.Clip(AssetRef<AnimationClip3DAsset>.From(AssetId.New()));
        BoneIndex[] chain = [0, 1, 2];
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            graph.IKChain(source, chain, target, weight, softReach: fraction)
        );
        graph.Output(graph.IKChain(source, chain, target, weight));
        var descriptor = graph.Build();
        var node = Assert.IsType<AnimationIKChainNodeDescriptor>(descriptor.Nodes[1]);
        Assert.Equal(0f, node.SoftReach);
        var invalid = new AnimationGraphDescriptor(
            descriptor.Name,
            descriptor.SkeletonId,
            descriptor.Parameters,
            descriptor.Slots,
            [descriptor.Nodes[0], node with { SoftReach = fraction }],
            descriptor.Output
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraphBinary.Write(invalid));
    }
}
