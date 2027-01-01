using System.Runtime.InteropServices;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public class LayoutTests
{
    [Fact]
    public void Entity_Size_Is_8()
    {
        Assert.Equal(8, Marshal.SizeOf<Entity>());
    }

    [Fact]
    public void Vec3_Size_Is_12()
    {
        Assert.Equal(12, Marshal.SizeOf<Vec3>());
    }

    [Fact]
    public void Quat_Size_Is_16()
    {
        Assert.Equal(16, Marshal.SizeOf<Quat>());
    }

    [Fact]
    public void Transform_Size_Is_40()
    {
        Assert.Equal(40, Marshal.SizeOf<FfiTransform3D>());
    }

    [Fact]
    public void ScriptTypeId_Size_Is_8()
    {
        Assert.Equal(8, Marshal.SizeOf<ScriptTypeId>());
    }

    [Fact]
    public void GCHandle_Size_Is_8()
    {
        Assert.Equal(8, Marshal.SizeOf<GCHandle>());
    }

    [Fact]
    public void NetworkSessionStatus_Layout_Matches_Rust()
    {
        Assert.Equal(24, Marshal.SizeOf<FfiSessionStatus>());
        Assert.Equal(8, Marshal.OffsetOf<FfiSessionStatus>(nameof(FfiSessionStatus.Generation)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiSessionStatus>(nameof(FfiSessionStatus.EngineEventsDropped)).ToInt32());
    }

    [Fact]
    public void NetworkStats_Layout_Matches_Rust()
    {
        Assert.Equal(224, Marshal.SizeOf<FfiNetStats>());
        Assert.Equal(0, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.ConnectCommands)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.CancelConnectCommands)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.DisconnectCommands)).ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.SendCommands)).ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.BroadcastCommands)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.CommandBackpressure)).ToInt32());
        Assert.Equal(48, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.CommandByteBackpressure)).ToInt32());
        Assert.Equal(56, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.CommandDisconnected)).ToInt32());
        Assert.Equal(64, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.TransportErrors)).ToInt32());
        Assert.Equal(72, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.ConnectionsOpened)).ToInt32());
        Assert.Equal(80, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.ConnectionsClosed)).ToInt32());
        Assert.Equal(88, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.FramesSent)).ToInt32());
        Assert.Equal(96, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.BytesSent)).ToInt32());
        Assert.Equal(104, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.TransportPayloadsReceived)).ToInt32());
        Assert.Equal(112, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.BytesReceived)).ToInt32());
        Assert.Equal(120, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.FramesReceived)).ToInt32());
        Assert.Equal(128, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.FrameDecodeErrors)).ToInt32());
        Assert.Equal(136, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.PartialFrames)).ToInt32());
        Assert.Equal(144, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.UnknownMessageIds)).ToInt32());
        Assert.Equal(152, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.RawMessagesRouted)).ToInt32());
        Assert.Equal(160, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.RawInboxMessagesDropped)).ToInt32());
        Assert.Equal(168, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.RawInboxBytesDropped)).ToInt32());
        Assert.Equal(176, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.TypedMessagesRouted)).ToInt32());
        Assert.Equal(184, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.TypedInboxMessagesDropped)).ToInt32());
        Assert.Equal(192, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.TypedInboxBytesDropped)).ToInt32());
        Assert.Equal(200, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.TypedDecodeErrors)).ToInt32());
        Assert.Equal(208, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.TapMessagesDropped)).ToInt32());
        Assert.Equal(216, Marshal.OffsetOf<FfiNetStats>(nameof(FfiNetStats.TapBytesDropped)).ToInt32());
    }

    [Fact]
    public void Camera2D_Layout_Matches_Rust()
    {
        Assert.Equal(128, Marshal.SizeOf<FfiCamera2D>());
        Assert.Equal(40, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.TargetTexture)).ToInt32());
        Assert.Equal(72, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.ZoneAnchor)).ToInt32());
        Assert.Equal(84, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.ZoneLayers)).ToInt32());
        Assert.Equal(93, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.RendererId)).ToInt32());
        Assert.Equal(109, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.ScalingMode)).ToInt32());
        Assert.Equal(110, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.FramingMode)).ToInt32());
        Assert.Equal(111, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.PixelSnapMode)).ToInt32());
        Assert.Equal(112, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.ReferenceWidth)).ToInt32());
        Assert.Equal(116, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.ReferenceHeight)).ToInt32());
        Assert.Equal(120, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.UpscaleFilter)).ToInt32());
        Assert.Equal(121, Marshal.OffsetOf<FfiCamera2D>(nameof(FfiCamera2D.SmoothCamera)).ToInt32());
    }

    [Fact]
    public void Camera3D_Layout_Matches_Rust()
    {
        Assert.Equal(192, Marshal.SizeOf<FfiCamera3D>());
        Assert.Equal(60, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.ExposureMinEv100)).ToInt32());
        Assert.Equal(80, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.ExposureHighPercent)).ToInt32());
        Assert.Equal(84, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.LensSensorHeight)).ToInt32());
        Assert.Equal(112, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.TargetTexture)).ToInt32());
        Assert.Equal(144, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.ZoneAnchor)).ToInt32());
        Assert.Equal(156, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.LensBladeCount)).ToInt32());
        Assert.Equal(160, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.ZoneLayers)).ToInt32());
        Assert.Equal(167, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.ExposureMode)).ToInt32());
        Assert.Equal(168, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.EnvironmentEffects)).ToInt32());
        Assert.Equal(169, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.HasExposureMode)).ToInt32());
        Assert.Equal(170, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.ExposureMetering)).ToInt32());
        Assert.Equal(171, Marshal.OffsetOf<FfiCamera3D>(nameof(FfiCamera3D.RendererId)).ToInt32());
    }

    [Fact]
    public void ZoneQuery_Layout_Matches_Rust()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiZoneSnapshotInfo>());
        Assert.Equal(0, Marshal.OffsetOf<FfiZoneSnapshotInfo>(nameof(FfiZoneSnapshotInfo.Revision)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiZoneSnapshotInfo>(nameof(FfiZoneSnapshotInfo.ZoneCount)).ToInt32());

        Assert.Equal(24, Marshal.SizeOf<FfiZoneQuery2DInfo>());
        Assert.Equal(0, Marshal.OffsetOf<FfiZoneQuery2DInfo>(nameof(FfiZoneQuery2DInfo.SnapshotRevision)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiZoneQuery2DInfo>(nameof(FfiZoneQuery2DInfo.Point)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiZoneQuery2DInfo>(nameof(FfiZoneQuery2DInfo.Layers)).ToInt32());

        Assert.Equal(24, Marshal.SizeOf<FfiZoneQuery3DInfo>());
        Assert.Equal(0, Marshal.OffsetOf<FfiZoneQuery3DInfo>(nameof(FfiZoneQuery3DInfo.SnapshotRevision)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiZoneQuery3DInfo>(nameof(FfiZoneQuery3DInfo.Point)).ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiZoneQuery3DInfo>(nameof(FfiZoneQuery3DInfo.Layers)).ToInt32());

        Assert.Equal(56, Marshal.SizeOf<FfiZoneContributionHeader>());
        Assert.Equal(
            0,
            Marshal.OffsetOf<FfiZoneContributionHeader>(nameof(FfiZoneContributionHeader.Entity)).ToInt32()
        );
        Assert.Equal(
            8,
            Marshal.OffsetOf<FfiZoneContributionHeader>(nameof(FfiZoneContributionHeader.ProfileId)).ToInt32()
        );
        Assert.Equal(
            24,
            Marshal.OffsetOf<FfiZoneContributionHeader>(nameof(FfiZoneContributionHeader.ResolvedWeight)).ToInt32()
        );
        Assert.Equal(
            32,
            Marshal.OffsetOf<FfiZoneContributionHeader>(nameof(FfiZoneContributionHeader.Factor)).ToInt32()
        );
        Assert.Equal(
            36,
            Marshal.OffsetOf<FfiZoneContributionHeader>(nameof(FfiZoneContributionHeader.Priority)).ToInt32()
        );
        Assert.Equal(
            40,
            Marshal.OffsetOf<FfiZoneContributionHeader>(nameof(FfiZoneContributionHeader.BlockOffset)).ToInt32()
        );
        Assert.Equal(
            44,
            Marshal.OffsetOf<FfiZoneContributionHeader>(nameof(FfiZoneContributionHeader.BlockLen)).ToInt32()
        );
        Assert.Equal(
            48,
            Marshal.OffsetOf<FfiZoneContributionHeader>(nameof(FfiZoneContributionHeader.IsGlobal)).ToInt32()
        );
    }

    [Fact]
    public void Transform_Position_Offset_Is_0()
    {
        Assert.Equal(0, Marshal.OffsetOf<FfiTransform3D>("Position").ToInt32());
    }

    [Fact]
    public void Transform_Rotation_Offset_Is_12()
    {
        Assert.Equal(12, Marshal.OffsetOf<FfiTransform3D>("Rotation").ToInt32());
    }

    [Fact]
    public void Transform_Scale_Offset_Is_28()
    {
        Assert.Equal(28, Marshal.OffsetOf<FfiTransform3D>("Scale").ToInt32());
    }

    [Fact]
    public void StatusCode_Ok_Is_Zero()
    {
        Assert.Equal(0, (int)StatusCode.Ok);
    }

    [Fact]
    public void StatusCode_EntityDead_Is_One()
    {
        Assert.Equal(1, (int)StatusCode.EntityDead);
    }
}
