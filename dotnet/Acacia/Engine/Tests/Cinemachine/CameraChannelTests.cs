using System.Reflection;
using System.Text.Json;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras3D;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Unit tests for <see cref="CameraChannel"/> and <see cref="CameraBrain3D.ChannelMatches"/>,
/// the pure helper that decides whether a vcam's channel overlaps a brain's mask.
/// The gather loop that calls this is native glue and is not unit-tested here;
/// the pure helper carries the logic and is directly accessible via InternalsVisibleTo.
/// </summary>
public class CameraChannelTests
{
    [Fact]
    public void Channels_AreTheSixteenLowBits()
    {
        Assert.Equal(1u, CameraChannel.Default.Value);
        Assert.Equal(1u << 1, CameraChannel.Channel01.Value);
        Assert.Equal(1u << 15, CameraChannel.Channel15.Value);
    }

    [Fact]
    public void OrAndAnd_CombineChannelBits()
    {
        CameraChannel both = CameraChannel.Channel01 | CameraChannel.Channel02;

        Assert.Equal(new CameraChannel(0b110u), both);
        Assert.Equal(CameraChannel.Channel02, both & CameraChannel.Channel02);
        Assert.Equal(new CameraChannel(0), both & CameraChannel.Default);
    }

    [Fact]
    public void Overlaps_IsTrueOnlyForASharedChannel()
    {
        CameraChannel both = CameraChannel.Channel01 | CameraChannel.Channel02;

        Assert.True(both.Overlaps(CameraChannel.Channel02));
        Assert.True(CameraChannel.Channel02.Overlaps(both));
        Assert.False(both.Overlaps(CameraChannel.Default));
        Assert.False(new CameraChannel(0).Overlaps(new CameraChannel(0)));
    }

    [Fact]
    public void ChannelsConvertToAndFromTheirUint()
    {
        uint bits = CameraChannel.Channel03 | CameraChannel.Channel04;
        CameraChannel channel = bits;

        Assert.Equal(0b1_1000u, bits);
        Assert.Equal(CameraChannel.Channel03 | CameraChannel.Channel04, channel);
    }

    /// <summary>
    /// A channel field is stored as a uint field: the engine manifest gives each channel
    /// field the uint slot, tag and default bits, and the woven field reads back the
    /// channels written to it.
    /// </summary>
    [Fact]
    public void ChannelFields_AreStoredAsUintFields()
    {
        string json = (string)
            typeof(AcaciaScript)
                .Assembly.GetType("Acacia.Generated.EcsFieldManifest", throwOnError: true)!
                .GetField("Json", BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!
                .GetRawConstantValue()!;
        using var document = JsonDocument.Parse(json);
        foreach (
            (Type owner, string name) in new[]
            {
                (typeof(VirtualCamera3D), nameof(VirtualCamera3D.OutputChannel)),
                (typeof(CameraBrain3D), nameof(CameraBrain3D.ChannelMask)),
            }
        )
        {
            JsonElement field = document
                .RootElement.GetProperty("types")
                .EnumerateArray()
                .Single(type => type.GetProperty("fullName").GetString() == owner.FullName)
                .GetProperty("fixedFields")
                .EnumerateArray()
                .Single(candidate => candidate.GetProperty("name").GetString() == name);
            Assert.Equal("u32", field.GetProperty("rustType").GetString());
            Assert.Equal(ScriptFieldTagContract.U32, field.GetProperty("typeTag").GetByte());
            Assert.Equal(4, field.GetProperty("size").GetInt32());
            Assert.True(field.GetProperty("hasInitializer").GetBoolean());
            Assert.Equal(CameraChannel.Default.Value, field.GetProperty("defaultValue").GetUInt32());
        }

        VirtualCamera3D camera = DetachedScripts.Create<VirtualCamera3D>();
        camera.OutputChannel = CameraChannel.Channel01 | CameraChannel.Channel15;
        Assert.Equal(new CameraChannel((1u << 1) | (1u << 15)), camera.OutputChannel);
    }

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
        Assert.True(
            CameraBrain3D.ChannelMatches(CameraChannel.Channel01, CameraChannel.Channel01 | CameraChannel.Default)
        );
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
        Assert.True(
            CameraBrain3D.ChannelMatches(CameraChannel.Channel01 | CameraChannel.Channel02, CameraChannel.Channel02)
        );
    }
}
