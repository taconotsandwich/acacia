using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class FloatCurveAssetTests
{
    private static readonly float[] SampleTimes = [-1.5f, 0f, 0.25f, 0.5f, 1.2f, 2f, 3.25f];

    [Fact]
    public void FloatCurvesUseTheirCatalogIdentity()
    {
        Assert.Equal("acacia.curve.floatcurve", Assets.CatalogTypeName<FloatCurveAsset>());
    }

    [Fact]
    public void AnUnloadedFloatCurveHasNoCurveToRead()
    {
        var asset = new FloatCurveAsset(AssetId.New(), ulong.MaxValue);

        Assert.Throws<InvalidOperationException>(() => asset.Curve);
    }

    [Fact]
    public void ALoadedFloatCurveReadsAsTheCurveItWasSavedWith()
    {
        if (!NativeAvailable())
            return;
        var expected = new Curve<float>(
            [
                CurveKey<float>.Hermite(0f, 1f, 0f, 2f),
                CurveKey<float>.Hermite(0.5f, 3f, -1f, -1f) with
                {
                    InWeight = 0.25f,
                    OutWeight = 0.75f,
                },
                CurveKey<float>.Hermite(2f, -1f, 0.5f, 0f),
            ],
            CurveInterpolation.CubicHermite
        )
        {
            PreExtrapolation = CurveExtrapolation.Loop,
            PostExtrapolation = CurveExtrapolation.PingPong,
        };
        var saved = new Dictionary<string, object>
        {
            ["interpolation"] = "CubicHermite",
            ["pre_extrapolation"] = "Loop",
            ["post_extrapolation"] = "PingPong",
            ["keys"] = new object[]
            {
                Key(0f, 1f, ("in_tangent", 0f), ("out_tangent", 2f)),
                Key(0.5f, 3f, ("in_tangent", -1f), ("out_tangent", -1f), ("in_weight", 0.25f), ("out_weight", 0.75f)),
                Key(2f, -1f, ("in_tangent", 0.5f), ("out_tangent", 0f)),
            },
        };

        WithTestWorld(() =>
        {
            Assert.False(Assets.TryGetLoaded(AssetRef<FloatCurveAsset>.From(AssetId.New()), out _));
            using var loaded = Load(Document(saved));
            AssertReadsAs(expected, loaded.Asset.Curve);
            Assert.True(Assets.TryGetLoaded(loaded.AssetRef, out var cached));
            using (cached)
            {
                Assert.True(cached.IsLoaded);
                AssertReadsAs(expected, cached.Asset.Curve);
            }
            Assert.False(Assets.TryGetLoaded(AssetRef<TextAsset>.From(loaded.AssetRef.Id), out _));
        });
    }

    [Fact]
    public void ScriptSerializerLoadedAsset_ReturnsNullForLoadedNativeAssetWithoutAllocatingHandle()
    {
        if (!NativeAvailable())
            return;
        var saved = new Dictionary<string, object> { ["keys"] = new object[] { Key(0.75f, 42.5f) } };

        WithTestWorld(() =>
        {
            using var loaded = Load(Document(saved));
            Assert.Equal(1, Assets.ResidentCount<FloatCurveAsset>());

            Assert.True(Assets.TryGetLoaded(loaded.AssetRef, out AssetHandle<FloatCurveAsset>? before));
            ulong beforeHandle = before.RawHandle;
            before.Dispose();

            FloatCurveAsset? resolved = ScriptSerializer.LoadedAsset<FloatCurveAsset>(TreeWriter.Of(loaded.AssetRef));
            Assert.Null(resolved);
            Assert.Equal(1, Assets.ResidentCount<FloatCurveAsset>());

            Assert.True(Assets.TryGetLoaded(loaded.AssetRef, out AssetHandle<FloatCurveAsset>? after));
            ulong afterHandle = after.RawHandle;
            after.Dispose();

            Assert.True(afterHandle > beforeHandle);
            for (ulong candidate = beforeHandle + 1; candidate < afterHandle; candidate++)
            {
                var probe = new FloatCurveAsset(loaded.AssetRef.Id, candidate);
                Assert.Throws<InvalidOperationException>(() => probe.Curve);
            }
        });
    }

    [Fact]
    public void AnEasedFloatCurveReadsItsEase()
    {
        if (!NativeAvailable())
            return;
        var expected = new Curve<float>([new CurveKey<float>(0f, 0f, Ease.InQuad), new CurveKey<float>(1f, 2f)]);
        var saved = new Dictionary<string, object>
        {
            ["keys"] = new object[] { Key(0f, 0f, ("ease", "InQuad")), Key(1f, 2f) },
        };

        WithTestWorld(() =>
        {
            using var loaded = Load(Document(saved));
            Curve<float> read = loaded.Asset.Curve;
            AssertReadsAs(expected, read);
            Assert.NotEqual(1f, read.Sample(0.5f));
        });
    }

    [Fact]
    public void AFloatCurveWithoutKeysSamplesZero()
    {
        if (!NativeAvailable())
            return;
        var saved = new Dictionary<string, object> { ["keys"] = Array.Empty<object>(), ["interpolation"] = "Step" };

        WithTestWorld(() =>
        {
            using var loaded = Load(Document(saved));
            Curve<float> read = loaded.Asset.Curve;
            Assert.Empty(read.Keys);
            Assert.Equal(CurveInterpolation.Step, read.Interpolation);
            Assert.Equal(0f, read.Sample(4f));
        });
    }

    [Fact]
    public void AFloatCurveOfAnotherSchemaDoesNotLoad()
    {
        if (!NativeAvailable())
            return;
        byte[] later = BinaryValueWriter.EncodeTable(
            new Dictionary<string, object>
            {
                ["type"] = "acacia.curve.floatcurve",
                ["schema"] = 1,
                ["curve"] = new Dictionary<string, object> { ["keys"] = Array.Empty<object>() },
            }
        );

        WithTestWorld(() =>
        {
            var error = Assert.Throws<InvalidOperationException>(() => Load(later));
            Assert.Contains("schema 1", error.Message);
        });
    }

    private static bool NativeAvailable() =>
        NativeFfiFixture.IsAvailable(
            "curve.float-curve-asset",
            "acacia_test_world_install",
            "acacia_test_world_uninstall",
            "acacia_test_world_load_float_curve",
            "acacia_float_curve_asset_curve",
            "acacia_asset_get_loaded_ref",
            "acacia_asset_resident_count"
        );

    private static void WithTestWorld(Action action)
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    /// <summary>
    /// The float curve document the asset pipeline bakes from an authored one holding <paramref name="curve"/>.
    /// </summary>
    private static byte[] Document(Dictionary<string, object> curve) =>
        BinaryValueWriter.EncodeTable(
            new Dictionary<string, object>
            {
                ["type"] = "acacia.curve.floatcurve",
                ["schema"] = 0,
                ["curve"] = curve,
            }
        );

    private static Dictionary<string, object> Key(float time, float value, params (string Name, object Value)[] fields)
    {
        var key = new Dictionary<string, object> { ["time"] = time, ["value"] = value };
        foreach (var (name, field) in fields)
            key[name] = field;
        return key;
    }

    /// <summary>
    /// Load <paramref name="document"/> into the test world's asset server as a float curve asset, and return the
    /// handle that keeps it loaded. Throws, with the native error, when the document does not load.
    /// </summary>
    private static unsafe AssetHandle<FloatCurveAsset> Load(byte[] document)
    {
        byte* id = stackalloc byte[16];
        fixed (byte* bytes = document)
        {
            if (NativeTestFixtures.acacia_test_world_load_float_curve((nint)bytes, document.Length, (nint)id) == 0)
                throw new InvalidOperationException(NativeErrors.Describe("The fixture float curve did not load."));
        }
        var handle = Assets.Load(
            AssetRef<FloatCurveAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)))
        );
        Assert.True(handle.IsLoaded, handle.Error);
        return handle;
    }

    private static void AssertReadsAs(Curve<float> expected, Curve<float> read)
    {
        Assert.Equal(expected.Keys, read.Keys);
        Assert.Equal(expected.Interpolation, read.Interpolation);
        Assert.Equal(expected.PreExtrapolation, read.PreExtrapolation);
        Assert.Equal(expected.PostExtrapolation, read.PostExtrapolation);
        foreach (float time in SampleTimes)
            Assert.Equal(expected.Sample(time), read.Sample(time));
    }
}
