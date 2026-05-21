using System.Runtime.InteropServices;
using Acacia.Engine.Lighting2D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Verifies that <see cref="FfiLight2D"/> has the layout that the Rust side
/// expects. The Rust struct is defined in
/// <c>crates/acacia-scripting-core/src/types.rs</c>.
///
/// All offsets assume a little-endian, naturally-aligned ABI (x64 and ARM64).
/// </summary>
public class Light2DLayoutTests
{
    [Fact]
    public void FfiLight2D_Size_Is_40()
    {
        Assert.Equal(40, Marshal.SizeOf<FfiLight2D>());
    }

    [Fact]
    public void FfiLight2D_LightType_Offset_Is_0()
    {
        Assert.Equal(0, Marshal.OffsetOf<FfiLight2D>(nameof(FfiLight2D.LightType)).ToInt32());
    }

    [Fact]
    public void FfiLight2D_ColorR_Offset_Is_4()
    {
        Assert.Equal(4, Marshal.OffsetOf<FfiLight2D>(nameof(FfiLight2D.ColorR)).ToInt32());
    }

    [Fact]
    public void FfiLight2D_Intensity_Offset_Is_16()
    {
        Assert.Equal(16, Marshal.OffsetOf<FfiLight2D>(nameof(FfiLight2D.Intensity)).ToInt32());
    }

    [Fact]
    public void FfiLight2D_Radius_Offset_Is_20()
    {
        Assert.Equal(20, Marshal.OffsetOf<FfiLight2D>(nameof(FfiLight2D.Radius)).ToInt32());
    }

    [Fact]
    public void FfiLight2D_DirectionX_Offset_Is_28()
    {
        Assert.Equal(28, Marshal.OffsetOf<FfiLight2D>(nameof(FfiLight2D.DirectionX)).ToInt32());
    }

    [Fact]
    public void FfiLight2D_Enabled_Offset_Is_36()
    {
        Assert.Equal(36, Marshal.OffsetOf<FfiLight2D>(nameof(FfiLight2D.Enabled)).ToInt32());
    }

    [Fact]
    public void Light2DType_Point_Is_0()
    {
        Assert.Equal(0, (int)Light2DType.Point);
    }

    [Fact]
    public void Light2DType_Directional_Is_1()
    {
        Assert.Equal(1, (int)Light2DType.Directional);
    }

    [Fact]
    public void Light2DType_Ambient_Is_2()
    {
        Assert.Equal(2, (int)Light2DType.Ambient);
    }
}
