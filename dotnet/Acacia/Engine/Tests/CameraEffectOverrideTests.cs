using Acacia.Engine.Post;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ZoneNative")]
public sealed class CameraEffectOverrideTests
{
    [Fact]
    public void CameraEffectProfilesHoldEveryAuthoredEffect()
    {
        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using (var renderBatch = ZoneOverrideRegistry.BeginRegistration("acacia-rendering3d-test"))
            {
                using var c = renderBatch.Register<ContactShadowOverride>();
                renderBatch.Commit();
            }

            using var bloom = ZoneOverrideRegistry.Register<BloomOverride>();
            using var grading = ZoneOverrideRegistry.Register<ColorGradingOverride>();
            using var tonemap = ZoneOverrideRegistry.Register<TonemapOverride>();
            using var dof = ZoneOverrideRegistry.Register<DepthOfFieldOverride>();
            using var blur = ZoneOverrideRegistry.Register<MotionBlurOverride>();
            using var contact = ZoneOverrideRegistry.Register<ContactShadowOverride>();
            using var exposure = ZoneOverrideRegistry.Register<ExposureOverride>();

            using var loaded = ZoneOverrideRuntimeTests.LoadProfile(
                ZoneOverrideRuntimeTests.ProfileDocument(
                    ZoneOverrideRuntimeTests.ProfileBlock(
                        contact,
                        new ContactShadowOverride { Length = SettingOverride<float>.Set(1.0f) }
                    ),
                    ZoneOverrideRuntimeTests.ProfileBlock(
                        dof,
                        new DepthOfFieldOverride
                        {
                            Enabled = SettingOverride<bool>.Set(true),
                            MaxBlurRadius = SettingOverride<float>.Set(0.01f),
                        }
                    ),
                    ZoneOverrideRuntimeTests.ProfileBlock(
                        blur,
                        new MotionBlurOverride
                        {
                            Enabled = SettingOverride<bool>.Set(false),
                            Amount = SettingOverride<float>.Set(0.25f),
                        }
                    )
                )
            );
            var profile = loaded.Asset;

            Assert.Equal(3, profile.TypeNames.Count);
            Assert.Contains("acacia.material.ContactShadow", profile.TypeNames);
            Assert.Contains("acacia.post.DepthOfField", profile.TypeNames);
            Assert.Contains("acacia.post.MotionBlur", profile.TypeNames);

            var gotContact = Assert.IsType<ContactShadowOverride>(profile.Get(contact));
            Assert.True(gotContact.Length.Overrides);
            Assert.Equal(1.0f, gotContact.Length.Value);

            var gotDof = Assert.IsType<DepthOfFieldOverride>(profile.Get(dof));
            Assert.True(gotDof.Enabled.Overrides);
            Assert.True(gotDof.Enabled.Value);
            Assert.Equal(0.01f, gotDof.MaxBlurRadius.Value);

            var gotBlur = Assert.IsType<MotionBlurOverride>(profile.Get(blur));
            Assert.False(gotBlur.Enabled.Value);
            Assert.Equal(0.25f, gotBlur.Amount.Value);
            Assert.False(gotBlur.MaxBlurRadius.Overrides);

            Assert.Null(profile.Get(bloom));
            Assert.Null(profile.Get(exposure));
        });
    }

    [Fact]
    public void CameraEffectProfilesWithInvalidValuesDoNotLoad()
    {
        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var dof = ZoneOverrideRegistry.Register<DepthOfFieldOverride>();
            using var blur = ZoneOverrideRegistry.Register<MotionBlurOverride>();

            foreach (float radius in new[] { -1f, -0.001f })
            {
                ZoneOverrideRuntimeTests.AssertProfileRejects(
                    ZoneOverrideRuntimeTests.ProfileDocument(
                        ZoneOverrideRuntimeTests.ProfileBlock("acacia.post.DepthOfField", ("max_blur_radius", radius))
                    ),
                    "max_blur_radius"
                );
            }

            foreach (float amount in new[] { 1.01f, -0.01f, 2f })
            {
                ZoneOverrideRuntimeTests.AssertProfileRejects(
                    ZoneOverrideRuntimeTests.ProfileDocument(
                        ZoneOverrideRuntimeTests.ProfileBlock("acacia.post.MotionBlur", ("amount", amount))
                    ),
                    "amount"
                );
            }

            ZoneOverrideRuntimeTests.AssertProfileRejects(
                ZoneOverrideRuntimeTests.ProfileDocument(
                    ZoneOverrideRuntimeTests.ProfileBlock("acacia.post.MotionBlur", ("max_blur_radius", -1f))
                ),
                "max_blur_radius"
            );
        });
    }
}
