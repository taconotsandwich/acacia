using System.Reflection;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Cameras3D;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Verifies that the source generator discovers the Cinemachine
/// <see cref="AcaciaScript"/> subclasses defined in the engine assembly and registers
/// them.
/// <para>
/// <b>How registration is triggered.</b> The <c>BehaviourRegistrationGenerator</c>
/// runs as an analyzer on every assembly it is attached to and emits an internal
/// <c>Acacia.Engine.ScriptRegistration</c> class whose
/// <c>RegisterManagedFactories()</c> calls
/// <c>ScriptRuntime.RegisterManagedScriptFactory&lt;T&gt;()</c> for every script the
/// <i>that</i> compilation can see. A Roslyn generator only sees its own
/// compilation's syntax, so:
/// </para>
/// <list type="bullet">
///   <item>the <b>engine</b> assembly's generated <c>ScriptRegistration</c> is the
///   one that registers <see cref="CameraBrain3D"/> and <see cref="VirtualCamera3D"/>;</item>
///   <item>the <b>test</b> assembly gets its own same-named <c>ScriptRegistration</c>
///   that only knows about test-local scripts.</item>
/// </list>
/// <para>
/// The generic <c>RegisterManagedScriptFactory&lt;T&gt;</c> flips
/// <c>ScriptRuntime.ScriptTypeSlot&lt;T&gt;</c>, and <c>ScriptRuntime</c> is a single
/// type living in the engine assembly, so the slot is shared no matter which
/// assembly's registration code runs. We must therefore run the <i>engine</i>
/// assembly's registration. In a game build a generated <c>[ModuleInitializer]</c>
/// (only emitted when <c>AcaciaGameAssembly=true</c>) would do this at load; the test
/// assembly has no such initializer, and the managed-factory path is the half that
/// does not touch the native <c>acacia_ffi</c> library (absent in a bare
/// <c>dotnet test</c> process). Because both assemblies expose an identically named
/// internal <c>Acacia.Engine.ScriptRegistration</c>, we resolve the engine's copy via
/// reflection on <c>typeof(VirtualCamera3D).Assembly</c> rather than by an ambiguous
/// direct call.
/// </para>
/// </summary>
public class CinemachineRegistrationTests
{
    static CinemachineRegistrationTests()
    {
        Assembly engine = typeof(VirtualCamera3D).Assembly;
        var registration = engine.GetType("Acacia.Engine.ScriptRegistration", throwOnError: true)!;
        var register = registration.GetMethod(
            "RegisterManagedFactories",
            BindingFlags.Static | BindingFlags.NonPublic | BindingFlags.Public)!;
        register.Invoke(null, null);
    }

    [Fact]
    public void CameraBrain3D_IsRegisteredScriptType()
    {
        Assert.True(ScriptRuntime.TryGetRegisteredScriptTypeId<CameraBrain3D>(out ulong typeId));
        Assert.NotEqual(0UL, typeId);
    }

    [Fact]
    public void VirtualCamera_IsRegisteredScriptType()
    {
        Assert.True(ScriptRuntime.TryGetRegisteredScriptTypeId<VirtualCamera3D>(out ulong typeId));
        Assert.NotEqual(0UL, typeId);
    }

    [Fact]
    public void CameraBrain2D_IsRegisteredScriptType()
    {
        Assert.True(ScriptRuntime.TryGetRegisteredScriptTypeId<CameraBrain2D>(out ulong typeId));
        Assert.NotEqual(0UL, typeId);
    }

    [Fact]
    public void VirtualCamera2D_IsRegisteredScriptType()
    {
        Assert.True(ScriptRuntime.TryGetRegisteredScriptTypeId<VirtualCamera2D>(out ulong typeId));
        Assert.NotEqual(0UL, typeId);
    }

    [Fact]
    public void CameraBrain3D_And_VirtualCamera_HaveDistinctTypeIds()
    {
        Assert.True(ScriptRuntime.TryGetRegisteredScriptTypeId<CameraBrain3D>(out ulong brainId));
        Assert.True(ScriptRuntime.TryGetRegisteredScriptTypeId<VirtualCamera3D>(out ulong vcamId));
        Assert.NotEqual(brainId, vcamId);
    }

    [Fact]
    public void CameraBrain2D_And_VirtualCamera2D_HaveDistinctTypeIds()
    {
        Assert.True(ScriptRuntime.TryGetRegisteredScriptTypeId<CameraBrain2D>(out ulong brainId));
        Assert.True(ScriptRuntime.TryGetRegisteredScriptTypeId<VirtualCamera2D>(out ulong vcamId));
        Assert.NotEqual(brainId, vcamId);
    }
}
