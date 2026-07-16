using System.Runtime.InteropServices;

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
    public void NetworkEvent_Layout_Matches_Rust()
    {
        Assert.Equal(288, Marshal.SizeOf<FfiNetEvent>());
        Assert.Equal(40, Marshal.OffsetOf<FfiNetEvent>(nameof(FfiNetEvent.DetailLen)).ToInt32());
        Assert.Equal(48, Marshal.OffsetOf<FfiNetEvent>(nameof(FfiNetEvent.Detail)).ToInt32());
    }

    [Fact]
    public void NetworkSessionStatus_Layout_Matches_Rust()
    {
        Assert.Equal(32, Marshal.SizeOf<FfiSessionStatus>());
        Assert.Equal(8, Marshal.OffsetOf<FfiSessionStatus>(nameof(FfiSessionStatus.Generation)).ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiSessionStatus>(nameof(FfiSessionStatus.FfiEventsDropped)).ToInt32());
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
