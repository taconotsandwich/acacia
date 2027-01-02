using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The registration calls, the gravity and the rigidbody members throw when the
/// native call behind them fails.
/// </summary>
public sealed class NativeStatusTests
{
    private const ulong UnregisteredScript = 0x5EED_0000_0000_00A1UL;

    [Fact]
    public void RegistrationCalls_ThrowWithoutAWorld()
    {
        if (!HasNativeWorld())
            return; // Fresh checkout without a built runtime: nothing to probe.

        AssertFails<InvalidOperationException>("Failed to register data type 'Probe'", () =>
            ScriptRuntime.RegisterDataType(7UL, "Probe")
        );
        AssertFails<InvalidOperationException>("Failed to set the execution order of script 0x5EED0000000000A1", () =>
            ScriptRuntime.SetScriptExecutionOrder(UnregisteredScript, 1)
        );
        AssertFails<InvalidOperationException>("Failed to set the scripts script 0x5EED0000000000A1 requires", () =>
            ScriptRuntime.SetScriptRequiredComponents(UnregisteredScript, [8UL])
        );
    }

    [Fact]
    public void PhysicsSettings_ThrowWithoutAWorld()
    {
        if (!HasNativeWorld())
            return;
        bool debugDraw = Physics3D.Physics3D.DebugDraw;
        PhysicsDebugFlags debugFlags = Physics3D.Physics3D.DebugFlags;

        AssertFails<PhysicsException>("Failed to read Physics3D.Gravity", () => _ = Physics3D.Physics3D.Gravity);
        AssertFails<PhysicsException>("Failed to set Physics3D.Gravity", () =>
            Physics3D.Physics3D.Gravity = Vector3.One
        );
        AssertFails<PhysicsException>("Failed to read the 2D gravity", () => _ = Physics2D.Physics2D.Gravity);
        AssertFails<PhysicsException>("Failed to set the 2D gravity", () => Physics2D.Physics2D.Gravity = Vector2.One);
        AssertFails<PhysicsException>("Failed to set Physics3D.DebugDraw", () =>
            Physics3D.Physics3D.DebugDraw = !debugDraw
        );
        AssertFails<PhysicsException>("Failed to set Physics3D.DebugFlags", () =>
            Physics3D.Physics3D.DebugFlags = ~debugFlags
        );

        Assert.Equal(debugDraw, Physics3D.Physics3D.DebugDraw);
        Assert.Equal(debugFlags, Physics3D.Physics3D.DebugFlags);
    }

    [Fact]
    public void Gravity_RoundTripsInAWorld()
    {
        if (!HasNativeWorld())
            return;

        WithWorld(() =>
        {
            Physics3D.Physics3D.Gravity = new Vector3(1f, -2f, 3f);

            Assert.Equal(new Vector3(1f, -2f, 3f), Physics3D.Physics3D.Gravity);
            // No physics world has this id, so it has no gravity to read.
            AssertFails<PhysicsException>("Failed to read the 2D gravity", () => Physics2D.Physics2D.GetGravity(99u));
        });
    }

    [Fact]
    public void Rigidbody3DMembers_ThrowWithoutARigidbody()
    {
        if (!HasNativeWorld())
            return;

        WithWorld(() =>
        {
            Entity bare = NativeMethods.acacia_entity_create();
            Entity gone = NativeMethods.acacia_entity_create();
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_destroy(gone));

            foreach (Entity entity in new[] { bare, gone })
            {
                var body = new Rigidbody3D(entity);
                AssertEachFails<RigidbodyException>(
                    () => _ = body.GravityScale,
                    () => body.GravityScale = 1f,
                    () => _ = body.LinearDamping,
                    () => body.LinearDamping = 1f,
                    () => _ = body.AngularDamping,
                    () => body.AngularDamping = 1f,
                    () => _ = body.MassOverride,
                    () => body.MassOverride = 1f,
                    () => _ = body.FreezeRotation,
                    () => body.FreezeRotation = default,
                    () => _ = body.FreezePosition,
                    () => body.FreezePosition = default,
                    () => _ = body.BodyType,
                    () => body.BodyType = BodyType.Static,
                    () => _ = body.CcdEnabled,
                    () => body.CcdEnabled = true,
                    () => _ = body.LinearVelocity,
                    () => body.LinearVelocity = Vector3.One,
                    () => _ = body.AngularVelocity,
                    () => body.AngularVelocity = Vector3.One,
                    () => body.AddForce(Vector3.One),
                    () => body.AddImpulse(Vector3.One),
                    () => body.AddTorque(Vector3.One),
                    () => body.AddTorqueImpulse(Vector3.One),
                    () => body.AddForceAtPosition(Vector3.One, Vector3.Zero),
                    () => body.AddImpulseAtPosition(Vector3.One, Vector3.Zero),
                    () => body.MovePosition(Vector3.One),
                    () => body.MoveRotation(Quaternion.Identity),
                    () => _ = body.Mass,
                    () => _ = body.CenterOfMass,
                    () => _ = body.IsSleeping,
                    () => body.WakeUp(),
                    () => body.Sleep()
                );
            }
        });
    }

    [Fact]
    public void Rigidbody2DMembers_ThrowWithoutARigidbody()
    {
        if (!HasNativeWorld())
            return;

        WithWorld(() =>
        {
            // The test world is built without the 2D physics plugin.
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_physics2d_test_world_register_components());
            Entity bare = NativeMethods.acacia_entity_create();
            Entity gone = NativeMethods.acacia_entity_create();
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_destroy(gone));

            foreach (Entity entity in new[] { bare, gone })
            {
                var body = new Rigidbody2D(entity);
                AssertEachFails<RigidbodyException>(
                    () => _ = body.GravityScale,
                    () => body.GravityScale = 1f,
                    () => _ = body.LinearDamping,
                    () => body.LinearDamping = 1f,
                    () => _ = body.AngularDamping,
                    () => body.AngularDamping = 1f,
                    () => _ = body.MassOverride,
                    () => body.MassOverride = 1f,
                    () => _ = body.FreezeRotation,
                    () => body.FreezeRotation = true,
                    () => _ = body.FreezePosition,
                    () => body.FreezePosition = default,
                    () => _ = body.BodyType,
                    () => body.BodyType = BodyType.Static,
                    () => _ = body.CcdEnabled,
                    () => body.CcdEnabled = true,
                    () => _ = body.WorldId,
                    () => body.WorldId = 1u,
                    () => _ = body.Interpolation,
                    () => body.Interpolation = default,
                    () => _ = body.LinearVelocity,
                    () => body.LinearVelocity = Vector2.One,
                    () => _ = body.AngularVelocity,
                    () => body.AngularVelocity = 1f,
                    () => body.AddForce(Vector2.One),
                    () => body.AddImpulse(Vector2.One),
                    () => body.AddTorque(1f),
                    () => body.AddTorqueImpulse(1f),
                    () => body.AddForceAtPosition(Vector2.One, Vector2.Zero),
                    () => body.AddImpulseAtPosition(Vector2.One, Vector2.Zero),
                    () => body.WakeUp()
                );
            }
        });
    }

    private static void AssertFails<TException>(string message, Action action)
        where TException : InvalidOperationException =>
        Assert.StartsWith(message, Assert.Throws<TException>(action).Message);

    private static void AssertEachFails<TException>(params Action[] actions)
        where TException : InvalidOperationException =>
        Assert.All(actions, static action => Assert.Throws<TException>(action));

    private static bool HasNativeWorld() =>
        NativeFfiFixture.IsAvailable(
            "native status checks",
            "acacia_test_world_install",
            "acacia_test_world_uninstall",
            "acacia_entity_create",
            "acacia_entity_destroy",
            "acacia_data_register_type",
            "acacia_script_set_execution_order",
            "acacia_script_set_required_components",
            "acacia_physics2d_get_gravity",
            "acacia_physics2d_test_world_register_components",
            "acacia_physics3d_get_gravity",
            "acacia_rigidbody2d_get",
            "acacia_rigidbody3d_get",
            "acacia_error_get_last",
            "acacia_error_clear"
        );

    private static void WithWorld(Action action)
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
