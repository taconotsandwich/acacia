using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationBoneLookupTests
{
    [Theory]
    [InlineData(0)]
    [InlineData(1)]
    [InlineData(32768)]
    [InlineData(65535)]
    public void NativeIndexPreservesTheUnsignedBoneRange(int index)
    {
        Assert.True(BoneIndex.TryFromNative(index, out var bone));
        Assert.Equal(index, (int)bone.Value);
    }

    [Fact]
    public void MissingBoneDoesNotBecomeTheRootBone()
    {
        Assert.False(BoneIndex.TryFromNative(-1, out _));
        Assert.True(BoneIndex.TryFromNative(0, out var root));
        Assert.Equal((ushort)0, root.Value);
    }

    [Theory]
    [InlineData(-2)]
    [InlineData(int.MinValue)]
    [InlineData(65536)]
    [InlineData(int.MaxValue)]
    public void InvalidNativeIndexCannotTruncateIntoAValidBone(int index)
    {
        Assert.Throws<InvalidOperationException>(() => BoneIndex.TryFromNative(index, out _));
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData(" ")]
    public void InvalidNamesAreRejectedBeforeNativeLookup(string? name)
    {
        var animator = new Animator3D(new Entity(0x0000000100000001UL));
        Assert.Throws<ArgumentException>(() => animator.TryGetBoneIndex(name!, out _));
    }

    [Fact]
    public void ResolvedBonesFeedIKAndLookAtWithoutNumericCasts()
    {
        Assert.True(BoneIndex.TryFromNative(0, out var root));
        Assert.True(BoneIndex.TryFromNative(1, out var mid));
        Assert.True(BoneIndex.TryFromNative(2, out var tip));
        var graph = AnimationGraph3D.Create("BoneLookup");
        var target = graph.Vector3("Target");
        var pole = graph.Vector3("Pole");
        var weight = graph.Float("Weight", 1f);
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:bone-lookup"));
        var pose = graph.IKTwoBone(graph.Clip(clip), root, mid, tip, target, pole, weight);
        graph.Output(graph.LookAt(pose, new[] { mid, tip }, target));
        var descriptor = graph.Build();
        var ik = Assert.Single(descriptor.Nodes.OfType<AnimationIKTwoBoneNodeDescriptor>());
        Assert.Equal(root, ik.Root);
        Assert.Equal(mid, ik.Mid);
        Assert.Equal(tip, ik.Tip);
        Assert.Equal(new[] { mid, tip }, Assert.Single(descriptor.Nodes.OfType<AnimationLookAtNodeDescriptor>()).Chain);
        Assert.NotEmpty(AnimationGraphBinary.Write(descriptor));
    }
}
