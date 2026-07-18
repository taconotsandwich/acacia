using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Acacia.Weaver;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{

    [Fact]
    public void Tier2_woven_reference_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier2FixtureAssembly(withLdflda: false);
        var woven = BuildTier2FixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The synthesized reference accessors (typed helper calls, upcast component
        // arguments, generic asset instantiation) must be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Theory]
    [InlineData(Tier2ForeignIdentity.AssetRef, "AssetField", "not an AssetRef<T>")]
    [InlineData(Tier2ForeignIdentity.Node, "NodeField", "neither a Node nor a Component")]
    [InlineData(Tier2ForeignIdentity.Component, "CameraField", "neither a Node nor a Component")]
    public void Tier2_manifest_rejects_foreign_same_name_engine_reference_types(
        Tier2ForeignIdentity foreignIdentity,
        string fieldName,
        string expected)
    {
        string dll = BuildTier2FixtureAssembly(
            withLdflda: false,
            foreignIdentity: foreignIdentity);

        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(RefMoverFqn, error.Message);
        Assert.Contains(fieldName, error.Message);
        Assert.Contains(expected, error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier2_weave_errors_loudly_on_ldflda_of_reference_field()
    {
        var dll = BuildTier2FixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(RefMoverFqn + ".NodeField", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    // ------------------------------------------------------------------
    // Tier-3 dynamic string weave: variable-size, native-storage-backed
    // properties driven by a version-stamped read cache
    // ------------------------------------------------------------------

    private const string GreeterFqn = "Acacia.Weaver.TestFixtures.SynthesizedGreeter";

    [Fact]
    public void Tier3_weave_rewrites_string_field_to_cached_native_property()
    {
        var dll = BuildTier3StringFixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(GreeterFqn);

        // The string field is gone; a same-named readable/writable property took it.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Message");
        var property = Assert.Single(type.Properties, p => p.Name == "Message");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        // The weaver added exactly one private read-cache field, of the engine's
        // ScriptStringFieldCache type, to back the property.
        var cacheField = Assert.Single(
            type.Fields, f => f.FieldType.FullName == "Acacia.Engine.ScriptStringFieldCache");
        Assert.False(cacheField.IsPublic, "the read cache is a private implementation field");

        // The accessors route through the string helpers (not the blob span or the
        // Unsafe.Read/Write value path), threading the cache field by reference.
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "ReadStringField"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "WriteStringField"));
        Assert.Equal(0, CountCalls(property.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));
        Assert.Equal(0, CountCalls(property.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Contains(
            property.GetMethod.Body.Instructions,
            i => i.OpCode == OpCodes.Ldflda && i.Operand == cacheField);
        Assert.Contains(
            property.SetMethod.Body.Instructions,
            i => i.OpCode == OpCodes.Ldflda && i.Operand == cacheField);

        // The constructor's string initializer store was discarded like any woven
        // field: native DynamicScriptFields is authoritative and is not attached
        // during construction, so a woven string has no managed default.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(0, CountCalls(ctor.Body.Instructions, "set_Message"));

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "get_Message"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "set_Message"));

        // A dynamic string has no fixed blob width, so its woven-table record is
        // name:0:0:13 (offset 0, size 0, dynamic-string tag 13).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("1:Message:0:0:13", (string)attribute.ConstructorArguments[2].Value);
    }

    [Fact]
    public void Tier3_woven_string_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier3StringFixtureAssembly(withLdflda: false);
        var woven = BuildTier3StringFixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The synthesized string accessors (a managed-ref ldflda to the cache field
        // threaded into the helper calls) must be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier3_weave_errors_loudly_on_ldflda_of_string_field()
    {
        var dll = BuildTier3StringFixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(GreeterFqn + ".Message", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    // ------------------------------------------------------------------
    // Tier-4 dynamic array weave: element loads/stores and length reads
    // rewritten in place to native array accessors (no managed array)
    // ------------------------------------------------------------------

    private const string ArrayScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedArrayScript";

    [Fact]
    public void Tier4_weave_rewrites_value_array_field_to_native_forwarders()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);

        // The array field is gone and, unlike a scalar/reference/string field, no
        // same-named property replaced it: element access is fused in place to
        // per-field forwarders instead.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Numbers");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Numbers");

        // The four forwarders the fused call sites target.
        var getter = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArrayGet");
        var setter = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArraySet");
        var length = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArrayLen");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArraySetAll");

        // Each forwarder routes through the matching AcaciaScript array helper -- the
        // fixed-width value-element helpers, not the string-element helpers.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "ReadArrayElementValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "WriteArrayElementValue"));
        Assert.Equal(1, CountCalls(length.Body.Instructions, "ReadArrayLength"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteArrayValue"));
        Assert.Equal(0, CountCalls(getter.Body.Instructions, "ReadArrayElementString"));

        // The read/write/length sites in Tick were fused to forwarder calls: no
        // managed array materialization (ldfld) and no ldelem/stelem/ldlen survive.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, i =>
            i.OpCode == OpCodes.Ldelem_I4 || i.OpCode == OpCodes.Stelem_I4 || i.OpCode == OpCodes.Ldlen);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArrayGet"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArraySet"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArrayLen"));

        // A whole-array assignment in a non-constructor method (`Numbers = new int[n]`)
        // becomes a SetAll forwarder call, not a stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Numbers>k__ArraySetAll"));

        // The constructor's field-initializer store was discarded: native storage is
        // authoritative and unattached during construction, so the array has no
        // managed default.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // A dynamic array has no fixed blob slot, so its woven-table record is
        // name:0:0:19 (offset 0, size 0, dynamic-array tag 19).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("1:Numbers:0:0:240", (string)attribute.ConstructorArguments[2].Value);
    }

    [Fact]
    public void Tier4_weave_rewrites_string_array_field_through_string_helpers()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);

        Assert.DoesNotContain(type.Fields, f => f.Name == "Names");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Names");

        var getter = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArrayGet");
        var setter = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArraySet");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArraySetAll");

        // String elements are variable-width, so the forwarders route through the
        // string element helpers (two-call get, length-prefixed set/whole-array set),
        // never the fixed-width value helpers.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "ReadArrayElementString"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "WriteArrayElementString"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteArrayStringValue"));
        Assert.Equal(0, CountCalls(getter.Body.Instructions, "ReadArrayElementValue"));

        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("1:Names:0:0:240", (string)attribute.ConstructorArguments[2].Value);
    }

    [Fact]
    public void Tier4_woven_array_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        foreach (var stringElement in new[] { false, true })
        {
            var unwoven = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: stringElement);
            var woven = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: stringElement);
            Weaver.Run(new WeaveOptions(woven, ReferencePaths));

            // The fused element accessors (forwarder calls threading the field name and
            // element tag into the generic/string helpers) and the ctor's discarded
            // initializer must be fully verifiable IL, on both element shapes.
            Assert.Empty(RunIlVerify(ilverify, unwoven));
            Assert.Empty(RunIlVerify(ilverify, woven));
        }
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_ldelema_of_array_element()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: true, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldelema", ex.Message);
        Assert.Contains(ArrayScriptFqn + ".Numbers", ex.Message);

        // A loud error must not leave a half-woven assembly behind.
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_weaves_array_element_compound_rmw_through_get_and_set()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withElementRmw: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);
        var increment = type.Methods.Single(method => method.Name == "IncrementElement");
        Assert.Equal(1, CountCalls(increment.Body.Instructions, "<Numbers>k__ArrayGet"));
        Assert.Equal(1, CountCalls(increment.Body.Instructions, "<Numbers>k__ArraySet"));
        Assert.DoesNotContain(increment.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Ldelema);
    }

    [Fact]
    public void Tier46_weaves_readonly_prefixed_array_address_without_orphaning_prefix()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withReadonlyElementRead: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);
        var read = type.Methods.Single(method => method.Name == "ReadElementByAddress");
        Assert.Equal(1, CountCalls(read.Body.Instructions, "<Numbers>k__ArrayGet"));
        Assert.Equal(0, CountCalls(read.Body.Instructions, "<Numbers>k__ArraySet"));
        Assert.DoesNotContain(read.Body.Instructions, instruction =>
            instruction.OpCode is { Code: Code.Readonly or Code.Ldelema });
    }

    [Fact]
    public void Tier46_rejects_no_check_prefix_on_array_address()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withNoCheckAddress: true);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("no-check prefix", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }
}
