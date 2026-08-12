using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Tweening;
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

        Assert.Throws<ArgumentOutOfRangeException>(() => CameraState3D.Lerp(invalidRotation, Valid3D, 0.5f));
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
        Assert.Throws<ArgumentOutOfRangeException>(() => blend.SetTarget(Valid3D, 0.1f, (Ease)200));
        Assert.Throws<ArgumentOutOfRangeException>(() => blend.Advance(float.NaN));
    }

    [Fact]
    public void CameraBlend2D_RejectsInvalidDurationEaseAndDelta()
    {
        var blend = new CameraBlend2D();

        Assert.Throws<ArgumentOutOfRangeException>(() => blend.SetTarget(Valid2D, -0.1f, Ease.Linear));
        Assert.Throws<ArgumentOutOfRangeException>(() => blend.SetTarget(Valid2D, 0.1f, (Ease)200));
        Assert.Throws<ArgumentOutOfRangeException>(() => blend.Advance(-0.1f));
    }

    [Fact]
    public void EaseEvaluator_RejectsUndefinedEaseAndNonFiniteT()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => EaseEvaluator.Evaluate((Ease)200, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => EaseEvaluator.Evaluate(Ease.Linear, float.NaN));
    }

    [Fact]
    public void CameraBrain3D_RejectsInvalidCandidatesAndChannels()
    {
        var brain = new CameraBrain3D();

        Assert.Throws<ArgumentOutOfRangeException>(() => new CameraBrain3D.Candidate(1, 0UL, Valid3D));
        Assert.Throws<ArgumentNullException>(() => brain.Resolve(null!, 0.016f));
        Assert.Throws<ArgumentOutOfRangeException>(() => brain.Resolve(Array.Empty<CameraBrain3D.Candidate>(), -0.1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => CameraBrain3D.ChannelMatches((CameraChannel)0, CameraChannel.Default));
        Assert.Throws<ArgumentOutOfRangeException>(() => CameraBrain3D.ChannelMatches(CameraChannel.Default, (CameraChannel)(1u << 31)));
    }

    [Fact]
    public void CameraBrain2D_RejectsInvalidCandidatesAndChannels()
    {
        var brain = new CameraBrain2D();

        Assert.Throws<ArgumentOutOfRangeException>(() => new CameraBrain2D.Candidate(1, 0UL, Valid2D));
        Assert.Throws<ArgumentNullException>(() => brain.Resolve(null!, 0.016f));
        Assert.Throws<ArgumentOutOfRangeException>(() => brain.Resolve(Array.Empty<CameraBrain2D.Candidate>(), float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => CameraBrain2D.ChannelMatches((CameraChannel)0, CameraChannel.Default));
    }

    [Fact]
    public void AnimationCurve_RejectsNonFiniteAndDuplicateKeys()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new AnimationCurve(new[] { float.NaN }, new[] { 1f }));
        Assert.Throws<ArgumentOutOfRangeException>(() => new AnimationCurve(new[] { 0f }, new[] { float.PositiveInfinity }));
        Assert.Throws<ArgumentException>(() => new AnimationCurve(new[] { 0f, 0f }, new[] { 1f, 2f }));
        Assert.Throws<ArgumentOutOfRangeException>(() => new AnimationCurve().Evaluate(float.NaN));
    }

    [Fact]
    public void VirtualCameraEvaluate_RejectsInvalidFieldStateBeforeEntityLookup()
    {
        // The lens/channel fields are woven blob-backed fields; each detached
        // VCam starts from an all-valid configuration and invalidates exactly
        // the field under test, so the guard that throws is unambiguous.
        Assert.Throws<ArgumentOutOfRangeException>(() => Valid3DVCam(v => v.FieldOfView = 0f).Evaluate());
        Assert.Throws<ArgumentOutOfRangeException>(() => Valid3DVCam(v => v.OutputChannel = (CameraChannel)0).Evaluate());
        Assert.Throws<ArgumentOutOfRangeException>(() => Valid2DVCam(v => v.Zoom = 0f).Evaluate());
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Valid2DVCam(v => v.Background = new Vector4(0f, 0f, 0f, 2f)).Evaluate());
    }

    private static VirtualCamera3D Valid3DVCam(Action<VirtualCamera3D> invalidate)
    {
        var vcam = DetachedScripts.Create<VirtualCamera3D>();
        vcam.OutputChannel = CameraChannel.Default;
        vcam.FieldOfView = 60f;
        vcam.NearClip = 0.1f;
        vcam.FarClip = 1000f;
        vcam.Dutch = 0f;
        invalidate(vcam);
        return vcam;
    }

    private static VirtualCamera2D Valid2DVCam(Action<VirtualCamera2D> invalidate)
    {
        var vcam = DetachedScripts.Create<VirtualCamera2D>();
        vcam.OutputChannel = CameraChannel.Default;
        vcam.Zoom = 1f;
        vcam.Background = new Vector4(0f, 0f, 0f, 1f);
        invalidate(vcam);
        return vcam;
    }
}
