using Acacia.Engine.Post;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ZoneNative")]
public sealed class CameraEffectOverrideTests
{
    [Fact]
    public void CameraEffectProfilesComposeWithoutDroppingOtherEffects()
    {
        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using (var postBatch = ZoneOverrideRegistry.BeginRegistration("acacia-post"))
            {
                using var _b = postBatch.Register<BloomOverride>();
                using var _g = postBatch.Register<ColorGradingOverride>();
                using var _t = postBatch.Register<TonemapOverride>();
                using var _d = postBatch.Register<DepthOfFieldOverride>();
                using var _m = postBatch.Register<MotionBlurOverride>();
                postBatch.Commit();
            }

            using (var renderBatch = ZoneOverrideRegistry.BeginRegistration("acacia-rendering3d-test"))
            {
                using var _c = renderBatch.Register<ContactShadowOverride>();
                using var _e = renderBatch.Register<ExposureOverride>();
                renderBatch.Commit();
            }

            global::Acacia.Engine.Post.ZoneOverrides.Register();
            global::Acacia.Engine.Rendering3D.ZoneOverrides.Register();

            using var bloom = ZoneOverrideRegistry.Register<BloomOverride>();
            using var grading = ZoneOverrideRegistry.Register<ColorGradingOverride>();
            using var tonemap = ZoneOverrideRegistry.Register<TonemapOverride>();
            using var dof = ZoneOverrideRegistry.Register<DepthOfFieldOverride>();
            using var blur = ZoneOverrideRegistry.Register<MotionBlurOverride>();
            using var contact = ZoneOverrideRegistry.Register<ContactShadowOverride>();
            using var exposure = ZoneOverrideRegistry.Register<ExposureOverride>();

            using var empty = new ZoneProfileAsset();
            using var p1 = empty.With(contact, new ContactShadowOverride
            {
                Length = ZoneValue<float>.Set(1.0f),
            });
            using var p2 = p1.With(dof, new DepthOfFieldOverride
            {
                Enabled = ZoneValue<bool>.Set(true),
                MaxBlurRadius = ZoneValue<float>.Set(0.01f),
            });
            using var p3 = p2.With(blur, new MotionBlurOverride
            {
                Enabled = ZoneValue<bool>.Set(false),
                Amount = ZoneValue<float>.Set(0.25f),
            });

            Assert.Equal(3, p3.TypeNames.Count);
            Assert.Contains("acacia.material.ContactShadows", p3.TypeNames);
            Assert.Contains("acacia.post.DepthOfField", p3.TypeNames);
            Assert.Contains("acacia.post.MotionBlur", p3.TypeNames);

            var gotContact = Assert.IsType<ContactShadowOverride>(p3.Get(contact));
            Assert.True(gotContact.Length.Overrides);
            Assert.Equal(1.0f, gotContact.Length.Value);

            var gotDof = Assert.IsType<DepthOfFieldOverride>(p3.Get(dof));
            Assert.True(gotDof.Enabled.Overrides);
            Assert.True(gotDof.Enabled.Value);
            Assert.Equal(0.01f, gotDof.MaxBlurRadius.Value);

            var gotBlur = Assert.IsType<MotionBlurOverride>(p3.Get(blur));
            Assert.False(gotBlur.Enabled.Value);
            Assert.Equal(0.25f, gotBlur.Amount.Value);
            Assert.False(gotBlur.MaxBlurRadius.Overrides);

            Assert.True(p3.Remove(dof));
            Assert.Null(p3.Get(dof));
            Assert.NotNull(p3.Get(contact));
            Assert.NotNull(p3.Get(blur));
        });
    }

    [Fact]
    public void CameraEffectProfilesRejectInvalidValues()
    {
        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var postBatch = ZoneOverrideRegistry.BeginRegistration("acacia-post");
            using var dof = postBatch.Register<DepthOfFieldOverride>();
            using var blur = postBatch.Register<MotionBlurOverride>();
            postBatch.Commit();

            using var profile = new ZoneProfileAsset();
            foreach (float radius in new[] { -1f, float.NaN })
            {
                var err = Assert.Throws<ZoneError>(() => profile.Insert(dof, new DepthOfFieldOverride
                {
                    MaxBlurRadius = ZoneValue<float>.Set(radius),
                }));
                Assert.Equal(ZoneErrorCode.InvalidValue, err.Code);
            }

            foreach (float amount in new[] { 1.01f, float.PositiveInfinity, float.NaN })
            {
                var err = Assert.Throws<ZoneError>(() => profile.Insert(blur, new MotionBlurOverride
                {
                    Amount = ZoneValue<float>.Set(amount),
                }));
                Assert.Equal(ZoneErrorCode.InvalidValue, err.Code);
            }

            var negErr = Assert.Throws<ZoneError>(() => profile.Insert(blur, new MotionBlurOverride
            {
                MaxBlurRadius = ZoneValue<float>.Set(-1f),
            }));
            Assert.Equal(ZoneErrorCode.InvalidValue, negErr.Code);
        });
    }
}
