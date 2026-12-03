using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

[CollectionDefinition("ZoneNative", DisableParallelization = true)]
public sealed class ZoneNativeCollectionDefinition { }

public enum ParitySampleMode
{
    Off = 0,
    Soft = 2,
}

[ZoneOverride(TypeName = "acacia.tests.ParityOverride", ResolveMode = ZoneResolveMode.Normalized)]
public partial struct ParityZoneOverride
{
    public ParityZoneOverride() { }

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0, 10.0 }, Units = "m")]
    public ZoneValue<float> Distance { get; set; } = ZoneValue<float>.Inherit(2.0f);

    [ZoneField(Blend = ZoneBlend.Lerp, Label = "Tint Color")]
    public ZoneValue<Color> Tint { get; set; } = ZoneValue<Color>.Inherit(Color.Black);

    [ZoneField(Blend = ZoneBlend.Step)]
    public ZoneValue<ParitySampleMode> Mode { get; set; } = ZoneValue<ParitySampleMode>.Inherit(ParitySampleMode.Off);

    [ZoneField(Blend = ZoneBlend.Step, AssetType = "acacia.image.texture")]
    public ZoneValue<AssetId> Lut { get; set; } = ZoneValue<AssetId>.Inherit(AssetId.Empty);

    [ZoneField(Blend = ZoneBlend.Step, NameScope = "anchor")]
    public ZoneValue<string> Anchor { get; set; } = ZoneValue<string>.Inherit(string.Empty);
}

[Collection("ZoneNative")]
public sealed class ZoneOverrideRuntimeTests
{
    internal static void WithTestWorld(Action action)
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            ZoneDeclarations.ClearDeclarations();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void GeneratedSchemaMatchesColorEnumAndReferenceKinds()
    {
        var schema = ParityZoneOverride.Schema;
        Assert.Equal("acacia.tests.ParityOverride", schema.TypeName);
        Assert.Equal(ZoneResolveMode.Normalized, schema.ResolveMode);
        Assert.Equal(5, schema.Fields.Count);
        Assert.Equal(ZoneValueKind.F32, schema.Fields[0].ValueKind);
        Assert.Equal(ZoneValueKind.Color, schema.Fields[1].ValueKind);
        Assert.Equal(ZoneValueKind.Enum, schema.Fields[2].ValueKind);
        Assert.Equal(2, schema.Fields[2].EnumValues.Count);
        Assert.Equal(ZoneValueKind.AssetReference, schema.Fields[3].ValueKind);
        Assert.Equal("acacia.image.texture", schema.Fields[3].AssetType);
        Assert.Equal(ZoneValueKind.NameReference, schema.Fields[4].ValueKind);
        Assert.Equal("anchor", schema.Fields[4].NameScope);
    }

    [Fact]
    public void NativeRoundTripHandlesColorLinearBlendEnumAssetsNamesAndDynamicBlocks()
    {
        WithTestWorld(() =>
        {
            using var batch = ZoneOverrideRegistry.BeginRegistration("zone-csharp-tests");
            using var parity = batch.Register<ParityZoneOverride>();
            batch.Commit();

            var texId = new AssetId(Guid.NewGuid());
            var input = new ParityZoneOverride
            {
                Distance = ZoneValue<float>.Set(4.5f),
                Tint = ZoneValue<Color>.Set(new Color(0.25f, 0.5f, 0.75f, 0.9f)),
                Mode = ZoneValue<ParitySampleMode>.Set(ParitySampleMode.Soft),
                Lut = ZoneValue<AssetId>.Set(texId),
                Anchor = ZoneValue<string>.Set("hero"),
            };

            using var profile = new ZoneProfile().With(parity, input);
            profile.Validate();
            var roundtripped = Assert.IsType<ParityZoneOverride>(profile.Get(parity));
            Assert.Equal(4.5f, roundtripped.Distance.Value);
            Assert.Equal(input.Tint.Value, roundtripped.Tint.Value);
            Assert.Equal(ParitySampleMode.Soft, roundtripped.Mode.Value);
            Assert.Equal(texId, roundtripped.Lut.Value);
            Assert.Equal("hero", roundtripped.Anchor.Value);

            Color mid = Color.FromLinear(Color.Black.ToLinear() * 0.5f + Color.White.ToLinear() * 0.5f);
            Assert.True(mid.R > 0.7f);
            Assert.Equal(1.0f, mid.A);

            byte[] wireColor = BinaryValueWriter.EncodeTable(new Dictionary<string, object>
            {
                ["type"] = "acacia.zone.zoneprofile",
                ["overrides"] = new object[]
                {
                    new Dictionary<string, object>
                    {
                        ["type_name"] = "acacia.tests.ParityOverride",
                        ["fields"] = new object[]
                        {
                            new Dictionary<string, object>
                            {
                                ["name"] = "tint",
                                ["overrides"] = true,
                                ["value"] = new Dictionary<string, object>
                                {
                                    ["r"] = 0.25f, ["g"] = 0.5f, ["b"] = 0.75f, ["a"] = 1.0f,
                                },
                            },
                            new Dictionary<string, object>
                            {
                                ["name"] = "mode",
                                ["overrides"] = true,
                                ["value"] = 2,
                            },
                        },
                    },
                },
            });
            using var decoded = ZoneProfile.Decode(wireColor);
            var got = Assert.IsType<ParityZoneOverride>(decoded.Get(parity));
            Assert.Equal(new Color(0.25f, 0.5f, 0.75f, 1.0f), got.Tint.Value);
            Assert.Equal(ParitySampleMode.Soft, got.Mode.Value);

            using var dynamicBinding = ZoneOverrideRegistry.Bind("acacia.tests.ParityOverride");
            var block = new ZoneFieldBlock(dynamicBinding);
            var before = block.Clone();
            var badEnum = Assert.Throws<ZoneError>(() =>
                block.Set("mode", ZoneValue<ZoneFieldValue>.Set(new ZoneFieldValue.Enum(99))));
            Assert.Equal(ZoneErrorCode.InvalidValue, badEnum.Code);
            Assert.Equal(before.Get("mode"), block.Get("mode"));

            Assert.Equal(AssetId.Empty, ZoneProfile.Load(AssetId.Empty).Id);
            var noServer = Assert.Throws<ZoneError>(() => profile.Publish(AssetId.Empty));
            Assert.Equal(ZoneErrorCode.UnavailableContent, noServer.Code);
            byte[] encoded = profile.Encode();
            using var redecoded = ZoneProfile.Decode(encoded);
            Assert.Equal(profile.Get(parity), redecoded.Get(parity));
        });
    }

    [Fact]
    public void ReloadExpiresOldBindingsRejectsConflictsAndSupportsDeclarationsUnload()
    {
        ZoneDeclarations.Unload();
        WithTestWorld(() =>
        {
            using var firstBatch = ZoneOverrideRegistry.BeginRegistration("reload-owner");
            using var oldBinding = firstBatch.Register<ParityZoneOverride>();
            Assert.Equal(ZoneErrorCode.StaleBinding, Assert.Throws<ZoneError>(() => _ = oldBinding.Schema).Code);
            firstBatch.Commit();
            Assert.Equal("acacia.tests.ParityOverride", oldBinding.Schema.TypeName);

            using var conflictBatch = ZoneOverrideRegistry.BeginRegistration("other-owner");
            using var conflictBinding = conflictBatch.Register<ParityZoneOverride>();
            var conflictErr = Assert.Throws<ZoneError>(() => conflictBatch.Commit());
            Assert.Equal(ZoneErrorCode.SchemaConflict, conflictErr.Code);
            Assert.Equal("acacia.tests.ParityOverride", oldBinding.Schema.TypeName);

            using var secondBatch = ZoneOverrideRegistry.BeginRegistration("reload-owner");
            using var newBinding = secondBatch.Register<ParityZoneOverride>();
            secondBatch.Commit();
            Assert.Equal(ZoneErrorCode.StaleBinding, Assert.Throws<ZoneError>(() => _ = oldBinding.Schema).Code);
            Assert.Equal("acacia.tests.ParityOverride", newBinding.Schema.TypeName);

            ZoneDeclarations.Declare("test:managed-asm", new[]
            {
                new ZoneSchema(
                    "acacia.tests.DeclaredOnly",
                    ZoneResolveMode.Ordered,
                    new[]
                    {
                        new ZoneFieldSchema(
                            "intensity",
                            ZoneValueKind.F32,
                            new ZoneFieldValue.F32(1.0f),
                            ZoneBlend.Lerp,
                            "Intensity",
                            "",
                            null,
                            Array.Empty<ZoneEnumValue>(),
                            null,
                            null),
                    }),
            });
            ZoneDeclarations.Begin();
            ZoneDeclarations.Complete();
            Assert.Contains(ZoneOverrideRegistry.Schemas, s => s.TypeName == "acacia.tests.DeclaredOnly");

            ZoneDeclarations.Unload();
            Assert.DoesNotContain(ZoneOverrideRegistry.Schemas, s => s.TypeName == "acacia.tests.DeclaredOnly");
        });
    }

    [Fact]
    public void AudioReverbSendRegistersFromZoneOverridesAndRoundTripsWithZoneProfile()
    {
        var schema = AudioReverbSend.Schema;
        Assert.Equal("acacia.audio.ReverbSend", schema.TypeName);
        Assert.Equal(ZoneResolveMode.Normalized, schema.ResolveMode);
        Assert.Equal(4, schema.Fields.Count);
        Assert.Equal("bus", schema.Fields[0].Name);
        Assert.Equal(ZoneValueKind.NameReference, schema.Fields[0].ValueKind);
        Assert.Equal("audio.bus", schema.Fields[0].NameScope);
        Assert.Equal(ZoneBlend.Step, schema.Fields[0].Blend);
        Assert.Equal("level", schema.Fields[1].Name);
        Assert.Equal(ZoneValueKind.F32, schema.Fields[1].ValueKind);
        Assert.Equal(ZoneBlend.Lerp, schema.Fields[1].Blend);
        Assert.Equal(0.0, schema.Fields[1].Range!.Value.Min);
        Assert.Null(schema.Fields[1].Range!.Value.Max);
        Assert.Equal("listener_mask", schema.Fields[2].Name);
        Assert.Equal(ZoneValueKind.U32, schema.Fields[2].ValueKind);
        Assert.Equal(0.0, schema.Fields[2].Range!.Value.Min);
        Assert.Equal(255.0, schema.Fields[2].Range!.Value.Max);
        Assert.Equal("fade_seconds", schema.Fields[3].Name);
        Assert.Equal(ZoneValueKind.F32, schema.Fields[3].ValueKind);
        Assert.Equal(0.0, schema.Fields[3].Range!.Value.Min);
        Assert.Equal(60.0, schema.Fields[3].Range!.Value.Max);

        WithTestWorld(() =>
        {
            using (var batch = ZoneOverrideRegistry.BeginRegistration("acacia-audio-spatial-test"))
            {
                using var _s = batch.Register<AudioReverbSend>();
                batch.Commit();
            }

            global::Acacia.Engine.ZoneOverrides.Register();
            using var reverb = ZoneOverrideRegistry.Register<AudioReverbSend>();
            var send = new AudioReverbSend
            {
                Bus = ZoneValue<string>.Set("HallVerb"),
                Level = ZoneValue<float>.Set(2.5f),
                ListenerMask = ZoneValue<uint>.Set(0x0Fu),
                FadeSeconds = ZoneValue<float>.Set(0.25f),
            };
            using var profile = new ZoneProfile().With(reverb, send);
            profile.Validate();

            byte[] encoded = profile.Encode();
            using var decoded = ZoneProfile.Decode(encoded);
            var roundtripped = Assert.IsType<AudioReverbSend>(decoded.Get(reverb));
            Assert.Equal("HallVerb", roundtripped.Bus.Value);
            Assert.Equal(2.5f, roundtripped.Level.Value);
            Assert.Equal(0x0Fu, roundtripped.ListenerMask.Value);
            Assert.Equal(0.25f, roundtripped.FadeSeconds.Value);
        });
    }
}
