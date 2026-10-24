using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public class ContactShadowOverrideTests
{
    [Fact]
    public void EncodingChangesOnlyContactParametersInTheExistingProfile()
    {
        byte[] existing = BinaryValueWriter.EncodeTable(new Dictionary<string, object>
        {
            ["type"] = "acacia.zone.zoneprofile",
            ["overrides"] = new Dictionary<string, object>
            {
                ["application.Other"] = new Dictionary<string, object>
                {
                    ["amount"] = new Dictionary<string, object>
                    {
                        ["overrides"] = true,
                        ["value"] = 7.0,
                    },
                },
            },
        });
        byte[] encoded = new ContactShadowOverride(Length: 2.5f, Thickness: 0.3f).EncodeProfile(existing);
        var document = BinaryValueReader.DecodeTable(encoded);
        Assert.Equal("acacia.zone.zoneprofile", document["type"]);
        var overrides = Assert.IsType<Dictionary<string, object>>(document["overrides"]);
        var other = Assert.IsType<Dictionary<string, object>>(overrides["application.Other"]);
        Assert.Equal(7.0, Assert.IsType<Dictionary<string, object>>(other["amount"])["value"]);
        var contact = Assert.IsType<Dictionary<string, object>>(overrides["acacia.material.ContactShadows"]);
        var length = Assert.IsType<Dictionary<string, object>>(contact["length"]);
        Assert.Equal(true, length["overrides"]);
        Assert.Equal(2.5, length["value"]);
        var distance = Assert.IsType<Dictionary<string, object>>(contact["max_distance"]);
        Assert.Equal(false, distance["overrides"]);
        Assert.Equal(50.0, distance["value"]);
        Assert.Equal(2, overrides.Count);
    }

    [Fact]
    public void EncodingRejectsInvalidLengthsAndUnrelatedAssets()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new ContactShadowOverride(Length: -1).EncodeProfile());
        Assert.Throws<ArgumentOutOfRangeException>(() => new ContactShadowOverride(MaxDistance: float.NaN).EncodeProfile());
        Assert.Throws<ArgumentOutOfRangeException>(() => new ContactShadowOverride(Thickness: float.PositiveInfinity).EncodeProfile());
        Assert.Throws<ArgumentException>(() => new ContactShadowOverride().EncodeProfile(
            TestDataPayload.Encode("type = \"AcaciaContactShadowFeature\"")));
        var empty = BinaryValueReader.DecodeTable(new ContactShadowOverride().EncodeProfile());
        Assert.Equal("acacia.zone.zoneprofile", empty["type"]);
    }
}
