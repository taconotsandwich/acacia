using System;
using System.Numerics;
using Acacia.Engine.Cameras3D;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Unit tests for <see cref="CameraBrain3D.ApplyDutch"/>, the pure helper that folds a
/// Dutch (roll) tilt into a camera orientation. Exercised without a native camera.
/// </summary>
public class CameraBrainDutchTests
{
    private const float Tol = 1e-5f;

    [Fact]
    public void ApplyDutch_Zero_ReturnsInputRotationUnchanged()
    {
        var rotation = Quaternion.CreateFromAxisAngle(Vector3.UnitY, 0.7f);
        var result = CameraBrain3D.ApplyDutch(rotation, 0f);

        Assert.Equal(rotation.X, result.X, Tol);
        Assert.Equal(rotation.Y, result.Y, Tol);
        Assert.Equal(rotation.Z, result.Z, Tol);
        Assert.Equal(rotation.W, result.W, Tol);
    }

    [Fact]
    public void ApplyDutch_Ninety_FromIdentity_RotatesUpAxisToRight()
    {
        // Roll of +90 deg about local forward (+Z) takes the up axis (+Y) to +X.
        // This pins both the sign and magnitude of the roll.
        var result = CameraBrain3D.ApplyDutch(Quaternion.Identity, 90f);
        var rolledUp = Vector3.Transform(Vector3.UnitY, result);

        Assert.Equal(Vector3.UnitX.X, rolledUp.X, Tol);
        Assert.Equal(Vector3.UnitX.Y, rolledUp.Y, Tol);
        Assert.Equal(Vector3.UnitX.Z, rolledUp.Z, Tol);
    }

    [Fact]
    public void ApplyDutch_PreservesLookAxis()
    {
        // A roll about the view axis must not change where the camera looks: the Z
        // (view) axis is invariant under the added roll for any base rotation.
        var rotation = Quaternion.CreateFromAxisAngle(
            Vector3.Normalize(new Vector3(0.3f, 0.8f, -0.5f)), 1.1f);
        var result = CameraBrain3D.ApplyDutch(rotation, 37f);

        var lookBefore = Vector3.Transform(Vector3.UnitZ, rotation);
        var lookAfter = Vector3.Transform(Vector3.UnitZ, result);

        Assert.Equal(lookBefore.X, lookAfter.X, Tol);
        Assert.Equal(lookBefore.Y, lookAfter.Y, Tol);
        Assert.Equal(lookBefore.Z, lookAfter.Z, Tol);
    }
}
