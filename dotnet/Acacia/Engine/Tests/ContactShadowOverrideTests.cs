using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ZoneNative")]
public sealed class ContactShadowOverrideTests
{
    [Fact]
    public void ProfileUpdatesIsolateClonesAndDecodeSchemaDefaults()
    {
        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var batch = ZoneOverrideRegistry.BeginRegistration("acacia-material");
            using var contact = batch.Register<ContactShadowOverride>();
            batch.Commit();

            using var baseProfile = new ZoneProfileAsset().With(
                contact,
                new ContactShadowOverride
                {
                    Length = SettingOverride<float>.Set(2.5f),
                    Thickness = SettingOverride<float>.Set(0.3f),
                }
            );

            using var clone = baseProfile.Clone();
            Assert.True(clone.Remove(contact));
            Assert.Null(clone.Get(contact));
            var preserved = Assert.IsType<ContactShadowOverride>(baseProfile.Get(contact));
            Assert.Equal(2.5f, preserved.Length.Value);
            Assert.Equal(0.3f, preserved.Thickness.Value);
            Assert.False(preserved.MaxDistance.Overrides);
            Assert.Equal(50.0f, preserved.MaxDistance.Value);

            byte[] wire = BinaryValueWriter.EncodeTable(
                new Dictionary<string, object>
                {
                    ["type"] = "acacia.zone.zoneprofile",
                    ["overrides"] = new object[]
                    {
                        new Dictionary<string, object>
                        {
                            ["type_name"] = "acacia.material.ContactShadow",
                            ["fields"] = new object[]
                            {
                                new Dictionary<string, object>
                                {
                                    ["name"] = "length",
                                    ["overrides"] = true,
                                    ["value"] = 3.25,
                                },
                            },
                        },
                    },
                }
            );

            using var decoded = ZoneProfileAsset.Decode(wire);
            var decodedValue = Assert.IsType<ContactShadowOverride>(decoded.Get(contact));
            Assert.True(decodedValue.Length.Overrides);
            Assert.Equal(3.25f, decodedValue.Length.Value);
            Assert.False(decodedValue.MaxDistance.Overrides);
            Assert.Equal(50.0f, decodedValue.MaxDistance.Value);
        });
    }

    [Fact]
    public void RuntimeHostRejectsUnknownTypesAndInvalidLengths()
    {
        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var batch = ZoneOverrideRegistry.BeginRegistration("acacia-material");
            using var contact = batch.Register<ContactShadowOverride>();
            batch.Commit();

            using var profile = new ZoneProfileAsset();
            foreach (
                var bad in new[]
                {
                    new ContactShadowOverride { Length = SettingOverride<float>.Set(-1f) },
                    new ContactShadowOverride { MaxDistance = SettingOverride<float>.Set(float.NaN) },
                    new ContactShadowOverride { Thickness = SettingOverride<float>.Set(float.PositiveInfinity) },
                }
            )
            {
                var err = Assert.Throws<ZoneError>(() => profile.Insert(contact, bad));
                Assert.Equal(ZoneErrorCode.InvalidValue, err.Code);
            }

            byte[] unknownWire = BinaryValueWriter.EncodeTable(
                new Dictionary<string, object>
                {
                    ["type"] = "acacia.zone.zoneprofile",
                    ["overrides"] = new object[]
                    {
                        new Dictionary<string, object>
                        {
                            ["type_name"] = "application.Other",
                            ["fields"] = new object[]
                            {
                                new Dictionary<string, object>
                                {
                                    ["name"] = "amount",
                                    ["overrides"] = true,
                                    ["value"] = 7.0,
                                },
                            },
                        },
                    },
                }
            );
            using var preservedUnknown = ZoneProfileAsset.Decode(unknownWire);
            Assert.Contains("application.Other", preservedUnknown.TypeNames);
            byte[] reencoded = preservedUnknown.Encode();
            using var reloadedUnknown = ZoneProfileAsset.Decode(reencoded);
            Assert.Contains("application.Other", reloadedUnknown.TypeNames);

            var badAsset = Assert.Throws<ZoneError>(() =>
                ZoneProfileAsset.Decode(TestDataPayload.Encode("type = \"AcaciaContactShadowFeatureAsset\""))
            );
            Assert.Equal(ZoneErrorCode.InvalidValue, badAsset.Code);
        });
    }
}
