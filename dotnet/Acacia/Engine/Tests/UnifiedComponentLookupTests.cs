using System;
using System.Buffers.Binary;
using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

// Top-level (non-`file`-scoped) so the BehaviourRegistrationGenerator can emit
// `script is Acacia.Engine.Tests.<Name>` and register a factory for each: the
// exact-script-type-id preference below only engages for registered script
// types. Two flat sibling scripts (neither a base of the other) let the base
// `AcaciaScript` query observe more than one assignable candidate without
// tripping the generator's type-pattern switch, which does not support a
// concrete script deriving from another concrete script.
internal sealed partial class LookupScript : AcaciaScript
{
}

internal sealed partial class OtherLookupScript : AcaciaScript
{
}

/// <summary>
/// Selection-policy tests for <see cref="ScriptLookup.SelectMatch{T}"/>, the pure
/// half of the native script lookup that decides which resolved script satisfies
/// a <c>Get&lt;T&gt;()</c>/<c>TryGet&lt;T&gt;()</c> query. The native
/// slot-enumeration half (<c>acacia_script_collect_handles</c>) — found-after-attach,
/// dispatch ordering, clone re-shell, detach, after-despawn, and off-thread — is
/// covered against a real world in
/// crates/acacia-scripting-ffi/src/ffi/script/tests.rs.
/// </summary>
public class UnifiedComponentLookupTests
{
    static UnifiedComponentLookupTests()
    {
        Register<LookupScript>();
        Register<OtherLookupScript>();

        static void Register<T>() where T : AcaciaScript, new()
        {
            string name = typeof(T).FullName ?? typeof(T).Name;
            ulong typeId = System.IO.Hashing.XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes(name));
            ScriptRuntime.RegisterManagedScriptFactory<T>(
                typeId,
                FieldlessLayoutId(),
                name,
                0,
                static () => new T());
        }
    }

    private static ulong FieldlessLayoutId()
    {
        var bytes = new List<byte>();
        byte[] marker = Encoding.UTF8.GetBytes("acacia-script-packet-layout-v1");
        AddUInt32(bytes, checked((uint)marker.Length));
        bytes.AddRange(marker);
        bytes.Add(0);
        AddUInt32(bytes, 0);
        AddUInt32(bytes, 1);
        AddUInt32(bytes, 0);
        AddUInt32(bytes, 0);
        return System.IO.Hashing.XxHash64.HashToUInt64(bytes.ToArray());

        static void AddUInt32(List<byte> target, uint value)
        {
            Span<byte> encoded = stackalloc byte[sizeof(uint)];
            BinaryPrimitives.WriteUInt32LittleEndian(encoded, value);
            target.AddRange(encoded.ToArray());
        }
    }

    [Fact]
    public void SelectMatch_ResolvesExactScriptType_SkippingNonMatchingScripts()
    {
        // The non-matching script is first in dispatch order; the exact-type-id
        // path must skip it and return the LookupScript instance.
        var other = new OtherLookupScript();
        var target = new LookupScript();
        var scripts = new AcaciaScript[] { other, target };

        Assert.True(ScriptLookup.SelectMatch<LookupScript>(scripts, out var found));
        Assert.Same(target, found);
    }

    [Fact]
    public void SelectMatch_ReturnsFirstAssignable_InDispatchOrder_ForBaseQuery()
    {
        // AcaciaScript is abstract and never a registered script type, so a base
        // query falls to "first assignable", which must be the first script in
        // dispatch order regardless of concrete type.
        var first = new OtherLookupScript();
        var second = new LookupScript();
        var scripts = new AcaciaScript[] { first, second };

        Assert.True(ScriptLookup.SelectMatch<AcaciaScript>(scripts, out var found));
        Assert.Same(first, found);
    }

    [Fact]
    public void SelectMatch_ReturnsFalse_WhenNoScriptMatches()
    {
        var scripts = new AcaciaScript[] { new OtherLookupScript() };

        Assert.False(ScriptLookup.SelectMatch<LookupScript>(scripts, out var found));
        Assert.Null(found);
    }

    [Fact]
    public void SelectMatch_ReturnsFalse_ForEmptyList()
    {
        Assert.False(ScriptLookup.SelectMatch<LookupScript>(Array.Empty<AcaciaScript>(), out var found));
        Assert.Null(found);
    }
}
