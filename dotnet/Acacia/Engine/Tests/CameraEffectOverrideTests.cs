using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public class CameraEffectOverrideTests
{
    [Fact]
    public void CameraEffectProfilesComposeWithoutDroppingOtherEffects()
    {
        byte[] contact = new ContactShadowOverride(Length: 1.0f).EncodeProfile();
        byte[] dof = new DepthOfFieldOverride(Enabled: true, MaxBlurRadius: 0.01f).EncodeProfile(contact);
        byte[] blur = new MotionBlurOverride(Enabled: false, Amount: 0.25f).EncodeProfile(dof);
        var document = BinaryValueReader.DecodeTable(blur);
        var overrides = Assert.IsType<Dictionary<string, object>>(document["overrides"]);
        Assert.Equal(3, overrides.Count);
        Assert.Contains("acacia.material.ContactShadows", overrides.Keys);
        var depth = Assert.IsType<Dictionary<string, object>>(overrides["acacia.post.DepthOfField"]);
        var enabled = Assert.IsType<Dictionary<string, object>>(depth["enabled"]);
        Assert.Equal(true, enabled["overrides"]);
        Assert.Equal(true, enabled["value"]);
        var motion = Assert.IsType<Dictionary<string, object>>(overrides["acacia.post.MotionBlur"]);
        var radius = Assert.IsType<Dictionary<string, object>>(motion["max_blur_radius"]);
        Assert.Equal(false, radius["overrides"]);
        var amount = Assert.IsType<Dictionary<string, object>>(motion["amount"]);
        Assert.Equal(0.25, amount["value"]);
        Assert.False((bool)Assert.IsType<Dictionary<string, object>>(motion["enabled"])["value"]);
    }

    [Fact]
    public void CameraEffectProfilesRejectInvalidValues()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new DepthOfFieldOverride(MaxBlurRadius: -1).EncodeProfile());
        Assert.Throws<ArgumentOutOfRangeException>(() => new DepthOfFieldOverride(MaxBlurRadius: float.NaN).EncodeProfile());
        Assert.Throws<ArgumentOutOfRangeException>(() => new MotionBlurOverride(Amount: 1.01f).EncodeProfile());
        Assert.Throws<ArgumentOutOfRangeException>(() => new MotionBlurOverride(Amount: float.PositiveInfinity).EncodeProfile());
        Assert.Throws<ArgumentOutOfRangeException>(() => new MotionBlurOverride(Amount: float.NaN).EncodeProfile());
        Assert.Throws<ArgumentOutOfRangeException>(() => new MotionBlurOverride(MaxBlurRadius: -1).EncodeProfile());
    }
}
