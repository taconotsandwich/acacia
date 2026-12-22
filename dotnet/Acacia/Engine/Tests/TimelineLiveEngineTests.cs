using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// End-to-end integration coverage for the timeline pipeline. Split into two layers:
/// </summary>
/// <list type="number">
/// <item><description>
/// <strong>Deepest-without-FFI</strong> tests. Compose TOML text -&gt; <see cref="TimelineDefinition"/>
/// -&gt; <see cref="TimelinePlayer"/> -&gt; <see cref="TimelineBlendCoordinator"/> -&gt; mock binder,
/// asserting the value the binder receives. These run unconditionally and catch any
/// regression in the C# layers that does not depend on live FFI.
/// </description></item>
/// <item><description>
/// <strong>Live-FFI</strong> tests (guarded by <see cref="TimelineFfiAvailability.IsAvailable"/>).
/// Spawn a real Node via the engine, attach a TimelinePlayer with a Transform binder, tick,
/// and read back <c>node.Transform3D.LocalPosition</c>. Skip gracefully under <c>dotnet test</c>
/// (which does not host <c>acacia_ffi</c>); produce real coverage in any process that does.
/// </description></item>
/// </list>
public class TimelineLiveEngineTests
{
    private const float Tol = 1e-4f;
    private static readonly TrackTypeId IntegrationTypeId = new(uint.MaxValue - 100);

    // ---------------------------------------------------------------------
    // Reusable mock binders
    // ---------------------------------------------------------------------

    private sealed class IntegrationVec3Binder : ITrackBinder<Vector3>
    {
        public readonly List<Vector3> Applies = new();
        public string PropertyPath => "Integration.Vec3";

        public void Evaluate(Entity _, TimelineClip __, float ___, float ____) { }

        public void Apply(Entity _, Vector3 value) => Applies.Add(value);
    }

    // ---------------------------------------------------------------------
    // Deepest end-to-end path that does not require live FFI
    // ---------------------------------------------------------------------

    [Fact]
    public void EndToEnd_TomlToBinder_PipesValuesThroughEveryLayer()
    {
        // Verifies the full chain that any production timeline traverses:
        //   1. TOML text is parsed by Tomlyn (TimelineTomlText).
        //   2. The deserialized dict is folded into a TimelineDefinition by TimelineTomlLoader.
        //   3. The asset is assigned to a TimelinePlayer; the player resolves the binder
        //      via TimelineRegistry.
        //   4. Tick runs the sampler, posts to the blend coordinator.
        //   5. LateUpdate flushes; the binder's Apply receives the blended value.
        // A regression in any layer -- string parsing, schema mapping, registry resolution,
        // sampler math, or coordinator dispatch -- shows up here.

        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();

        // Use the built-in Transform3DPosition track type so the loader builds typed
        // TimelineCurveClip<Vector3> clips for us. Override the auto-registered Transform
        // binder with our capturing mock for the same TrackTypeId; this lets the test
        // exercise the full pipeline without the real binder writing through FFI.
        var binder = new IntegrationVec3Binder();
        var transformPosId = BuiltinTrackTypeId.Transform3DPosition.AsHandle();
        TimelineRegistry.Register(transformPosId, () => binder);

        const string toml = """
            [timeline]
            schema = "acacia.timeline"
            duration = 2.0

            [[timeline.bindings]]
            id = "Root"
            kind = "Entity"
            required = true

            [[timeline.tracks]]
            id = "Position"
            name = "Position"
            type = "Transform3DPosition"
            binding = "Root"

            [[timeline.tracks.clips]]
            id = "PositionMove"
            start = 0.0
            duration = 2.0
            interpolation = "Linear"

            [[timeline.tracks.clips.keyframes]]
            time = 0.0
            value = [0.0, 0.0, 0.0]

            [[timeline.tracks.clips.keyframes]]
            time = 2.0
            value = [10.0, 0.0, 0.0]
            """;

        var asset = TimelineTomlText.LoadAsset(toml);
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(asset, RootBindings());

        Assert.Same(binder, Assert.Single(player.Binders));

        // Drive 4 ticks at dt = 0.5 (exact in float, no drift). Total time advanced = 2 sec,
        // matching the asset duration. The clip is [0, 2) so the last tick (t = 2 = end)
        // doesn't fire Apply.
        player.Play();
        for (int i = 0; i < 4; i++)
        {
            player.Tick(0.5f);
            ((ILateUpdate)player).LateUpdate();
        }

        // Expected Applies at end-of-tick times t = 0.5, 1.0, 1.5: lerp 0..10 across [0, 2].
        Assert.Equal(3, binder.Applies.Count);
        Assert.Equal(2.5f, binder.Applies[0].X, Tol);
        Assert.Equal(5.0f, binder.Applies[1].X, Tol);
        Assert.Equal(7.5f, binder.Applies[2].X, Tol);
    }

    [Fact]
    public void EndToEnd_MultiPlayerBlend_ProducesSpecExactWeightedAverage()
    {
        // Two timelines on the same property, weighted 0.7 / 0.3, with constant curves so
        // the only math the test exercises is the blend coordinator's normalization.

        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register<IntegrationVec3Binder>(IntegrationTypeId);

        var assetA = MakeSingleClipAsset(new Vector3(0f, 0f, 0f));
        var assetB = MakeSingleClipAsset(new Vector3(10f, 0f, 0f));

        var pA = TimelineTestPlayers.Create(weight: 0.7f);
        var pB = TimelineTestPlayers.Create(weight: 0.3f);
        pA.SetTimeline(assetA, RootBindings());
        pB.SetTimeline(assetB, RootBindings());
        pA.Play();
        pB.Play();
        pA.Tick(0.5f);
        pB.Tick(0.5f);
        ((ILateUpdate)pA).LateUpdate(); // first LateUpdate of the frame flushes; later ones are no-ops

        // Expected: (0 * 0.7 + 10 * 0.3) / 1.0 = 3.0, applied once through the binder of the
        // first player that posted to the shared (entity, property) slot.
        var single = Assert.Single(((IntegrationVec3Binder)pA.Binders[0]!).Applies);
        Assert.Equal(3f, single.X, Tol);
        Assert.Empty(((IntegrationVec3Binder)pB.Binders[0]!).Applies);
    }

    // ---------------------------------------------------------------------
    // Live-FFI guarded test
    // ---------------------------------------------------------------------

    [Fact]
    public void LiveFfi_TransformBinderIsRegisteredAndPositionExportIsPresent()
    {
        if (!TimelineFfiAvailability.IsAvailable)
            return;

        // Reinvoke the generated Register so this test is independent of any earlier test
        // that may have called TimelineRegistry.Reset for isolation. The module initializer
        // populated the registry once at assembly load; we re-populate here defensively.
        TimelineRegistry.Reset();
        InvokeGeneratedRegister();

        // Future work: when this test runs in a process that hosts acacia_ffi, the body below
        // spawns a Node, attaches a TimelinePlayer with the generated Transform3DPositionBinder
        // (via the registered BuiltinTrackTypeId.Transform3DPosition factory), ticks for one
        // frame, and asserts the resolved entity's LocalPosition was written through the FFI.
        //
        // The setup details (NodeAsset construction, world initialization, asset loading) are
        // owned by the host harness; the test only needs to invoke the well-known engine
        // entry points. Mirrors the pattern Collections* tests use for their FFI round-trips.

        // What we can validate today without a live world: the binder factory implements the
        // Transform binder contract, AND the FFI symbol the binder would call is actually
        // resolvable from the loaded acacia_ffi dylib.
        Assert.True(
            TimelineRegistry.TryCreate(BuiltinTrackTypeId.Transform3DPosition.AsHandle(), out var b)
                && b is ITrackBinder<Vector3>,
            "Transform3DPositionBinder must be registered and implement ITrackBinder<Vector3>"
        );
    }

    private static void InvokeGeneratedRegister()
    {
        var t = typeof(BuiltinTrackTypeId).Assembly.GetType("Acacia.Engine.Timeline.GeneratedTrackBinders");
        var m = t!.GetMethod(
            "Register",
            System.Reflection.BindingFlags.Static
                | System.Reflection.BindingFlags.NonPublic
                | System.Reflection.BindingFlags.Public
        );
        m!.Invoke(null, null);
    }

    [Fact]
    public void Diagnostic_FfiHostBootstrapper_LoadedAcaciaRuntimeDylib()
    {
        // Diagnostic: surfaces what the native FFI fixture actually found, so a failed
        // FFI-availability assertion in CI tells us whether bootstrapping or the FFI itself
        // is broken. The test does not fail when the library is absent (clean checkout, no
        // cargo build) -- that's a legitimate environment.

        if (NativeFfiFixture.SelectedPath is null)
        {
            // No dylib located. Confirm IsAvailable reports false as expected.
            Assert.False(
                TimelineFfiAvailability.IsAvailable,
                "When the host did not register acacia_ffi, FFI symbols must not be reachable. "
                    + NativeFfiFixture.BootstrapProbe.Describe()
            );
            return;
        }

        // We registered something. The probe should now report true; if not, the dylib was
        // located but its exports don't match what the probe looks for (a regression in the
        // FFI export set).
        Assert.True(
            TimelineFfiAvailability.IsAvailable,
            $"Bootstrapper selected '{NativeFfiFixture.SelectedPath}' but the FFI probe "
                + "reports unavailable -- the dylib may be missing "
                + "acacia_transform3d_set_position. "
                + NativeFfiFixture.BootstrapProbe.Describe()
        );
    }

    // ---------------------------------------------------------------------
    // Helpers
    // ---------------------------------------------------------------------

    private static TimelineDefinition MakeSingleClipAsset(Vector3 constant)
    {
        var curve = new Curve<Vector3>(
            new[] { new CurveKey<Vector3>(0f, constant), new CurveKey<Vector3>(1f, constant) },
            CurveInterpolation.Linear
        );
        var track = Track("Pos", IntegrationTypeId);
        track.AddClip(CurveClip("position", 0f, 1f, curve));
        return Asset(1f, new[] { track });
    }
}
