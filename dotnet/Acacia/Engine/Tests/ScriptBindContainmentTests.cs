using System;
using Xunit;

namespace Acacia.Engine.Tests;

// Top-level partial AcaciaScript subclasses so the BehaviourRegistrationGenerator
// (wired up as an Analyzer in the test csproj) accepts them. A general (base)
// script binds without a transform; a 3D script requires a Transform3D on its
// node and so throws from BindDimensionalTransform when bound to a bare entity
// that has none -- exactly the dimensional-mismatch case the containment
// guards against.
internal sealed partial class ContainmentGeneralScript : AcaciaScript
{
}

internal sealed partial class ContainmentDimensionalScript : AcaciaScript3D
{
}

// Exercises the two containment seams added for the "Scripts" bullet of
// V1 node-dimensionality invariant:
//   (a) PlayModeRuntime.TryBindScriptForAttach -- a dimensional script on a
//       node lacking the matching transform is skipped and reported, never
//       allowed to abort the whole attach batch.
//   (b) ScriptBridge.Guard -- the boundary guard every [UnmanagedCallersOnly]
//       entry point routes through, so a managed exception cannot cross the
//       unmanaged boundary (undefined behaviour under NativeAOT).
public class ScriptBindContainmentTests
{
    [Fact]
    public void TryBindScriptForAttach_GeneralScript_BindsWithoutTransform()
    {
        var entity = new Entity { Bits = 0x0000000100000001UL };
        var script = new ContainmentGeneralScript();

        bool bound = PlayModeRuntime.TryBindScriptForAttach(
            script, entity, nameof(ContainmentGeneralScript));

        Assert.True(bound);
        Assert.Equal(entity.Bits, script.Entity.Inner.Bits);
    }

    [Fact]
    public void TryBindScriptForAttach_DimensionalScriptMissingTransform_IsContained()
    {
        // A 3D script on a node with no Transform3D: BindDimensionalTransform
        // throws. The containment must catch it, return false (skip this one),
        // and -- critically -- not let the exception escape.
        var entity = new Entity { Bits = 0x0000000100000002UL };
        var script = new ContainmentDimensionalScript();

        bool bound = PlayModeRuntime.TryBindScriptForAttach(
            script, entity, nameof(ContainmentDimensionalScript));

        Assert.False(bound);
        Assert.Equal(0UL, script.Entity.Inner.Bits);
    }

    [Fact]
    public void Guard_SwallowsExceptionFromCallbackBody()
    {
        // Mirrors what the [UnmanagedCallersOnly] entry points do: a throwing
        // callback body must be contained, not propagated across the boundary.
        var ex = Record.Exception(() =>
            ScriptBridge.Guard("test", 0xABCD, () => throw new InvalidOperationException("boom")));

        Assert.Null(ex);
    }

    [Fact]
    public void Guard_RunsCallbackBodyOnSuccess()
    {
        bool ran = false;
        ScriptBridge.Guard("test", 0, () => ran = true);
        Assert.True(ran);
    }
}
