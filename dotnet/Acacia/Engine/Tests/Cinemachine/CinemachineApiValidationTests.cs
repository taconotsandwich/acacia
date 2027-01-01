using System.Numerics;
using System.Reflection;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class CinemachineApiValidationTests
{
    private static CameraState3D Valid3D => CameraState3D.Default;

    private static CameraState2D Valid2D => CameraState2D.Default;

    [Fact]
    public void CameraState3D_LerpRejectsInvalidStateAndT()
    {
        CameraState3D invalidRotation = Valid3D;
        invalidRotation.Rotation = default;
        CameraState3D invalidFieldOfView = Valid3D;
        invalidFieldOfView.Lens = CameraLens.Default with { FieldOfView = MathF.PI };

        Assert.Throws<ArgumentOutOfRangeException>(() => CameraState3D.Lerp(invalidRotation, Valid3D, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => CameraState3D.Lerp(Valid3D, invalidFieldOfView, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => CameraState3D.Lerp(Valid3D, Valid3D, float.NaN));
    }

    [Fact]
    public void CameraState2D_LerpRejectsInvalidStateAndT()
    {
        CameraState2D invalidZoom = Valid2D;
        invalidZoom.Zoom = 0f;

        Assert.Throws<ArgumentOutOfRangeException>(() => CameraState2D.Lerp(invalidZoom, Valid2D, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => CameraState2D.Lerp(Valid2D, Valid2D, float.PositiveInfinity));
    }

    [Fact]
    public void CameraBlend3D_RejectsInvalidDurationEaseAndDelta()
    {
        var blend = new CameraBlend3D();

        Assert.Throws<ArgumentOutOfRangeException>(() => blend.SetTarget(Valid3D, -0.1f, Ease.Linear));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            blend.SetTarget(Valid3D, 0.1f, new Ease(new FfiEase { Tag = 200 }))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => blend.Advance(float.NaN));
    }

    [Fact]
    public void CameraBlend2D_RejectsInvalidDurationEaseAndDelta()
    {
        var blend = new CameraBlend2D();

        Assert.Throws<ArgumentOutOfRangeException>(() => blend.SetTarget(Valid2D, -0.1f, Ease.Linear));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            blend.SetTarget(Valid2D, 0.1f, new Ease(new FfiEase { Tag = 200 }))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => blend.Advance(-0.1f));
    }

    [Fact]
    public void EaseEvaluator_RejectsUndefinedEaseAndNonFiniteT()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.FromBuiltInIndex(200));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Ease(new FfiEase { Tag = 200 }).Evaluate(0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.Linear.Evaluate(float.NaN));
    }

    [Fact]
    public void CameraBrain3D_RejectsInvalidCandidatesAndChannels()
    {
        var brain = new CameraBrain3D();

        Assert.Throws<ArgumentOutOfRangeException>(() => new CameraCandidate3D(1, default, Valid3D));
        Assert.Throws<ArgumentNullException>(() => brain.Resolve(null!, 0.016f));
        Assert.Throws<ArgumentOutOfRangeException>(() => brain.Resolve(Array.Empty<CameraCandidate3D>(), -0.1f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            CameraBrain3D.ChannelMatches(new CameraChannel(0), CameraChannel.Default)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            CameraBrain3D.ChannelMatches(CameraChannel.Default, new CameraChannel(1u << 31))
        );
    }

    [Fact]
    public void CameraBrain2D_RejectsInvalidCandidatesAndChannels()
    {
        var brain = new CameraBrain2D();

        Assert.Throws<ArgumentOutOfRangeException>(() => new CameraCandidate2D(1, default, Valid2D));
        Assert.Throws<ArgumentNullException>(() => brain.Resolve(null!, 0.016f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            brain.Resolve(Array.Empty<CameraCandidate2D>(), float.PositiveInfinity)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            CameraBrain2D.ChannelMatches(new CameraChannel(0), CameraChannel.Default)
        );
    }

    [Fact]
    public void VirtualCameraEvaluate_RejectsInvalidFieldStateBeforeEntityLookup()
    {
        // The lens/channel fields are woven blob-backed fields; each detached
        // VCam starts from an all-valid configuration and invalidates exactly
        // the field under test, so the guard that throws is unambiguous.
        Assert.Throws<ArgumentOutOfRangeException>(() => Valid3DVCam(v => v.Dutch = float.NaN).Evaluate());
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Valid3DVCam(v => v.OutputChannel = new CameraChannel(0)).Evaluate()
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Valid2DVCam(v => v.Zoom = 0f).Evaluate());
    }

    [Fact]
    public void VirtualCamera3D_RejectsAnInvalidLens()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Valid3DVCam(v => v.Lens = CameraLens.Default with { Aperture = 0f })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Valid3DVCam(v => v.Lens = CameraLens.Default with { FieldOfView = 0f })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Valid3DVCam(v => v.Lens = CameraLens.Default with { FarClip = CameraLens.Default.NearClip })
        );

        // A detached blob starts zeroed, so a lens that was never written has a zero
        // field of view, clip planes, sensor, aperture and focus distance, which
        // evaluation rejects.
        var vcam = DetachedScripts.Create<VirtualCamera3D>();
        vcam.OutputChannel = CameraChannel.Default;
        Assert.Throws<ArgumentOutOfRangeException>(() => vcam.Evaluate());
    }

    [Fact]
    public void CameraState3D_LerpRejectsAnInvalidLens()
    {
        CameraState3D invalidLens = Valid3D;
        invalidLens.Lens = CameraLens.Default with { BladeCount = 2 };

        Assert.Throws<ArgumentOutOfRangeException>(() => CameraState3D.Lerp(invalidLens, Valid3D, 0.5f));
    }

    [Fact]
    public void CameraFollow_DampingIsTheSecondsToCloseAllButOneEthOfTheWay()
    {
        float left = MathF.Exp(-1f);
        Vector2 flat = CameraFollow2D.DampedMove(Vector2.Zero, new Vector2(10f, 0f), 0.5f, 0.5f);
        Assert.Equal(10f * (1f - left), flat.X, 4);
        Vector3 deep = CameraFollow3D.DampedMove(Vector3.Zero, new Vector3(0f, 0f, 10f), 0.5f, 0.25f);
        Assert.Equal(10f * (1f - left * left), deep.Z, 4);

        Assert.Equal(new Vector2(10f, 0f), CameraFollow2D.DampedMove(Vector2.Zero, new Vector2(10f, 0f), 0.01f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            CameraFollow3D.DampedMove(Vector3.Zero, Vector3.One, 0.01f, -1f)
        );
    }

    /// <summary>A target moves, its camera follows, the bounds hold the camera and the brain reads it last.</summary>
    [Fact]
    public void CameraScripts_RunInAFixedOrderAfterTheOthers()
    {
        static int Order<T>() => typeof(T).GetCustomAttribute<ExecutionOrderAttribute>()!.Value;

        Assert.Equal((1000, 1100, 1200), (Order<CameraFollow2D>(), Order<CameraConfiner2D>(), Order<CameraBrain2D>()));
        Assert.Equal((1000, 1100, 1200), (Order<CameraFollow3D>(), Order<CameraConfiner3D>(), Order<CameraBrain3D>()));
    }

    private static VirtualCamera3D Valid3DVCam(Action<VirtualCamera3D> invalidate)
    {
        var vcam = DetachedScripts.Create<VirtualCamera3D>();
        vcam.OutputChannel = CameraChannel.Default;
        vcam.Dutch = 0f;
        vcam.Lens = CameraLens.Default;
        invalidate(vcam);
        return vcam;
    }

    private static VirtualCamera2D Valid2DVCam(Action<VirtualCamera2D> invalidate)
    {
        var vcam = DetachedScripts.Create<VirtualCamera2D>();
        vcam.OutputChannel = CameraChannel.Default;
        vcam.Zoom = 1f;
        vcam.ClearColor = Color.Black;
        invalidate(vcam);
        return vcam;
    }
}
