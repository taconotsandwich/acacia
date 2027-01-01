using Acacia.Engine.Rendering3D;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ZoneNative")]
public sealed class ContactShadowOverrideTests
{
    [Fact]
    public void LoadedProfilesFillSchemaDefaultsForFieldsTheyLeaveOut()
    {
        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var batch = ZoneOverrideRegistry.BeginRegistration("acacia-material");
            using var contact = batch.Register<ContactShadowOverride>();
            batch.Commit();

            using var authored = ZoneOverrideRuntimeTests.LoadProfile(
                ZoneOverrideRuntimeTests.ProfileDocument(
                    ZoneOverrideRuntimeTests.ProfileBlock(
                        contact,
                        new ContactShadowOverride
                        {
                            Length = SettingOverride<float>.Set(2.5f),
                            Thickness = SettingOverride<float>.Set(0.3f),
                        }
                    )
                )
            );
            var preserved = Assert.IsType<ContactShadowOverride>(authored.Asset.Get(contact));
            Assert.Equal(2.5f, preserved.Length.Value);
            Assert.Equal(0.3f, preserved.Thickness.Value);
            Assert.False(preserved.MaxDistance.Overrides);
            Assert.Equal(50.0f, preserved.MaxDistance.Value);

            using var partial = ZoneOverrideRuntimeTests.LoadProfile(
                ZoneOverrideRuntimeTests.ProfileDocument(
                    ZoneOverrideRuntimeTests.ProfileBlock("acacia.material.ContactShadow", ("length", 3.25))
                )
            );
            var decodedValue = Assert.IsType<ContactShadowOverride>(partial.Asset.Get(contact));
            Assert.True(decodedValue.Length.Overrides);
            Assert.Equal(3.25f, decodedValue.Length.Value);
            Assert.False(decodedValue.MaxDistance.Overrides);
            Assert.Equal(50.0f, decodedValue.MaxDistance.Value);
            Assert.False(decodedValue.Thickness.Overrides);

            using var empty = ZoneOverrideRuntimeTests.LoadProfile(ZoneOverrideRuntimeTests.ProfileDocument());
            Assert.Null(empty.Asset.Get(contact));
            Assert.Empty(empty.Asset.TypeNames);
        });
    }

    [Fact]
    public void ProfilesKeepUnknownTypesAndDropInvalidLengths()
    {
        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var batch = ZoneOverrideRegistry.BeginRegistration("acacia-material");
            using var contact = batch.Register<ContactShadowOverride>();
            batch.Commit();

            foreach (
                var (field, bad) in new (string, float)[]
                {
                    ("length", -1f),
                    ("max_distance", -0.5f),
                    ("thickness", -2f),
                }
            )
            {
                ZoneOverrideRuntimeTests.AssertProfileDrops(
                    ZoneOverrideRuntimeTests.ProfileDocument(
                        ZoneOverrideRuntimeTests.ProfileBlock("acacia.material.ContactShadow", (field, bad))
                    ),
                    contact,
                    field
                );
            }

            using var preservedUnknown = ZoneOverrideRuntimeTests.LoadProfile(
                ZoneOverrideRuntimeTests.ProfileDocument(
                    ZoneOverrideRuntimeTests.ProfileBlock("application.Other", ("amount", 7.0))
                )
            );
            Assert.Contains("application.Other", preservedUnknown.Asset.TypeNames);
            Assert.Null(preservedUnknown.Asset.Get(contact));

            var badAsset = Assert.Throws<InvalidOperationException>(() =>
                ZoneOverrideRuntimeTests.LoadProfile(
                    TestDataPayload.Encode("type = \"acacia.render3d.contactshadowfeature\"")
                )
            );
            Assert.Contains("InvalidValue", badAsset.Message);
        });
    }
}
