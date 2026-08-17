using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras3D;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Unit tests for <see cref="CameraBrain3D.ChannelMatches"/>, the pure helper that
/// decides whether a vcam's <see cref="CameraChannel"/> overlaps a brain's mask.
/// The gather loop that calls this is native glue and is not unit-tested here;
/// the pure helper carries the logic and is directly accessible via InternalsVisibleTo.
/// </summary>
public class CameraChannelTests
{
    [Fact]
    public void DefaultAndDefault_Matches()
    {
        // Single-brain default: both sides are Default — must see each other.
        Assert.True(CameraBrain3D.ChannelMatches(CameraChannel.Default, CameraChannel.Default));
    }

    [Fact]
    public void Channel01_And_Default_DoesNotMatch()
    {
        // A vcam on Channel01 is invisible to a brain tuned to Default only.
        Assert.False(CameraBrain3D.ChannelMatches(CameraChannel.Channel01, CameraChannel.Default));
    }

    [Fact]
    public void Channel01_And_MaskContainingChannel01AndDefault_Matches()
    {
        // A brain whose mask includes Channel01 (plus Default) sees a Channel01 vcam.
        Assert.True(CameraBrain3D.ChannelMatches(
            CameraChannel.Channel01,
            CameraChannel.Channel01 | CameraChannel.Default));
    }

    [Fact]
    public void Channel02_And_Channel01_DoesNotMatch()
    {
        // Distinct non-overlapping channels: vcam on Channel02, brain on Channel01.
        Assert.False(CameraBrain3D.ChannelMatches(CameraChannel.Channel02, CameraChannel.Channel01));
    }

    [Fact]
    public void Channel01OrChannel02_And_Channel02_Matches()
    {
        // Vcam broadcasting on two channels; brain listening to one of them — must match.
        Assert.True(CameraBrain3D.ChannelMatches(
            CameraChannel.Channel01 | CameraChannel.Channel02,
            CameraChannel.Channel02));
    }
}
