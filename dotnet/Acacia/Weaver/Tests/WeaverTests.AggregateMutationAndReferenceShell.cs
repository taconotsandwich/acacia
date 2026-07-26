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
    public void SchemaV1_real_compiler_aggregate_root_is_ilverify_clean()
    {
        IlVerifyInvocation? ilverify = FindIlVerify();
        if (ilverify is null)
        {
            return;
        }
        var unwoven = StageAggregateCompilerFixture(AggregateRootManifest());
        var woven = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));
        Assert.Empty(RunIlVerify(ilverify, woven).Except(RunIlVerify(ilverify, unwoven)));
    }

    [Fact]
    public void SchemaV1_aggregate_class_local_alias_mutation_is_rejected_loudly()
    {
        var dll = StageAggregateCompilerFixture(
            AggregateRootManifest(AggregateAliasMutationScriptFqn));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("managed address escapes into a byref local", error.Message);
        Assert.Contains("MutateLocalAlias", error.Message);
    }

    [Fact]
    public void SchemaV1_aggregate_reference_passed_by_value_is_rejected_loudly()
    {
        var dll = StageAggregateCompilerFixture(
            AggregateRootManifest(AggregateByValueEscapeScriptFqn));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("LoseRootMutation", error.Message);
        Assert.Contains("LoseListMutation", error.Message);
        Assert.Contains("passed as ref/out/in parameter", error.Message);
    }

    [Fact]
    public void SchemaV1_aggregate_alias_return_calls_are_rejected_loudly()
    {
        var dll = StageAggregateCompilerFixture(
            AggregateRootManifest(AggregateAliasReturnScriptFqn));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("returns a mutable aggregate alias", error.Message);
        Assert.Contains("MutateItemsView", error.Message);
        Assert.Contains("MutateChildView", error.Message);
        Assert.Contains("MutateRef", error.Message);
        Assert.Contains("MutateItemsMethod", error.Message);
        Assert.Contains("MutateChildMethod", error.Message);
        Assert.Contains("MutateObjectCast", error.Message);
        Assert.Contains("MutateInterface", error.Message);
        Assert.Contains("MutateBase", error.Message);
        Assert.Contains("MutateWrapper", error.Message);
        Assert.Contains("MutateNullableWrapper", error.Message);
        Assert.Contains("MutateGenericWrapper", error.Message);
        Assert.Contains("MutateGenericMethodWrapper", error.Message);
        Assert.Contains("MutateNullableGenericMethodWrapper", error.Message);
    }

    [Theory]
    [InlineData("name", "requires name to equal its exact memberPath")]
    [InlineData("value_kind", "compiled type")]
    [InlineData("orphan", "stale or unreachable memberPath")]
    public void SchemaV1_aggregate_manifest_forgery_is_rejected(
        string flaw, string expected)
    {
        string manifest = AggregateRootManifest();
        manifest = flaw switch
        {
            "name" => manifest.Replace(
                "\"name\":\"Settings.Nested.Number\"",
                "\"name\":\"Settings.Nested.Stale\"",
                StringComparison.Ordinal),
            "value_kind" => manifest.Replace(
                "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateNestedValue\",\"isValueType\":true",
                "\"typeName\":\"ignored.diagnostic.name\",\"isValueType\":false",
                StringComparison.Ordinal),
            "orphan" => manifest.Replace(
                "\"aggregateFields\":[",
                "\"aggregateFields\":[{\"name\":\"Settings.Ghost\"," +
                "\"memberPath\":[\"Settings\",\"Ghost\"]," +
                "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateRoot\"," +
                "\"isValueType\":false},",
                StringComparison.Ordinal),
            _ => throw new InvalidOperationException(flaw),
        };
        var dll = StageAggregateCompilerFixture(manifest);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void SchemaV1_aggregate_root_rejects_nonserializable_intermediate_node()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        using (var assembly = AssemblyDefinition.ReadAssembly(
                   dll,
                   new ReaderParameters { InMemory = true }))
        {
            TypeDefinition nested = assembly.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.AggregateNestedValue");
            nested.Attributes &= ~TypeAttributes.Serializable;
            WriteSchemaV1FixtureAssembly(assembly, dll);
        }

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("non-[Serializable]", error.Message);
        Assert.Contains("Settings.Nested", error.Message);
    }

    [Fact]
    public void SchemaV1_real_compiler_struct_aggregate_root_is_rewritten_by_value()
    {
        var dll = StageAggregateCompilerFixture(AggregateStructRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateStructRootScriptFqn);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Settings");
        PropertyDefinition property = Assert.Single(
            script.Properties, property => property.Name == "Settings");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        MethodDefinition mutate = script.Methods.Single(method => method.Name == "Mutate");
        Assert.Equal(3, CountCalls(mutate.Body.Instructions, "get_Settings"));
        Assert.Equal(1, CountCalls(mutate.Body.Instructions, "set_Settings"));
        Assert.Equal(2, CountCallsContaining(
            mutate.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCallsContaining(mutate.Body.Instructions, "AggregateLeafSet"));
        Assert.Equal(0, CountCalls(
            mutate.Body.Instructions, "<Settings.Samples>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "Snapshot").Body.Instructions,
            "get_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "Replace").Body.Instructions,
            "set_Settings"));
    }

    [Fact]
    public void SchemaV1_aggregate_class_default_uses_private_constructor_and_keeps_nonserialized_state()
    {
        var dll = StageAggregateCompilerFixture(PrivateCtorAggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition root = woven.MainModule.GetType(
            "Acacia.Weaver.TestFixtures.PrivateCtorAggregateRoot");
        MethodDefinition factory = root.Methods.Single(
            method => method.Name == "<Acacia>k__AggregateCreate");
        MethodReference constructor = Assert.IsAssignableFrom<MethodReference>(
            factory.Body.Instructions.Single(instruction => instruction.OpCode == OpCodes.Newobj).Operand);
        Assert.True(constructor.Resolve().IsPrivate);
        Assert.Contains(root.Fields, field => field.Name == "Sentinel" && field.IsNotSerialized);
        Assert.DoesNotContain(root.Methods, method =>
            method.Name.Contains("Sentinel", StringComparison.Ordinal) &&
            method.Name.Contains("AcaciaAggregate", StringComparison.Ordinal));

        TypeDefinition script = woven.MainModule.GetType(PrivateCtorAggregateRootScriptFqn);
        PropertyDefinition property = script.Properties.Single(property => property.Name == "Settings");
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, factory.Name));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, factory.Name));
    }

    [Fact]
    public void SchemaV1_aggregate_root_reads_same_assembly_serializable_base_fields_privately()
    {
        var dll = StageAggregateCompilerFixture(AggregateInheritedRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition baseType = woven.MainModule.GetType(
            "Acacia.Weaver.TestFixtures.AggregateBase`1");
        Assert.True(baseType.Fields.Single(field => field.Name == "_baseValue").IsPrivate);
        Assert.Contains(baseType.Methods, method => method.Name == "<_baseValue>k__AcaciaAggregateGet");
        Assert.Contains(baseType.Methods, method => method.Name == "<_baseValue>k__AcaciaAggregateSet");

        TypeDefinition script = woven.MainModule.GetType(AggregateInheritedRootScriptFqn);
        PropertyDefinition property = script.Properties.Single(property => property.Name == "Settings");
        Assert.Equal(2, CountCallsContaining(property.GetMethod.Body.Instructions, "AggregateLeafGet"));
    }

    [Fact]
    public void SchemaV1_struct_private_ctor_and_inherited_aggregate_roots_are_ilverify_clean()
    {
        IlVerifyInvocation? ilverify = FindIlVerify();
        if (ilverify is null)
        {
            return;
        }

        foreach (string manifest in new[]
                 {
                     AggregateStructRootManifest(),
                     PrivateCtorAggregateRootManifest(),
                     AggregateInheritedRootManifest(),
                     AggregateNestedGenericManifest("diagnostic-only"),
                     AggregateCtorManifest(),
                     AggregateSharedRootManifest(incompatible: false),
                 })
        {
            var unwoven = StageAggregateCompilerFixture(manifest);
            var woven = StageAggregateCompilerFixture(manifest);
            Weaver.Run(new WeaveOptions(woven, ReferencePaths));
            Assert.Empty(RunIlVerify(ilverify, woven).Except(RunIlVerify(ilverify, unwoven)));
        }
    }

    [Theory]
    [InlineData(AggregateBranchMutationScriptFqn, "cannot be woven safely")]
    [InlineData(AggregateRefEscapeScriptFqn, "returned by reference")]
    public void SchemaV1_aggregate_branch_and_ref_escape_are_rejected_loudly(
        string fullName, string expected)
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest(fullName));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void SchemaV1_nested_closed_generic_member_path_is_authoritative()
    {
        var dll = StageAggregateCompilerFixture(AggregateNestedGenericManifest(
            "diagnostic-only<not-the-compiled-nested-type>"));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateNestedGenericScriptFqn);
        PropertyDefinition property = Assert.Single(
            script.Properties, candidate => candidate.Name == "Settings");
        MethodReference[] accessors = property.GetMethod.Body.Instructions
            .Concat(property.SetMethod.Body.Instructions)
            .Where(instruction => instruction.Operand is MethodReference method &&
                                  method.Name.Contains("AcaciaAggregate", StringComparison.Ordinal))
            .Select(instruction => (MethodReference)instruction.Operand)
            .ToArray();
        Assert.Contains(accessors, method =>
            method.Name == "<_outer>k__AcaciaAggregateGet" &&
            method.DeclaringType is GenericInstanceType);
        Assert.Contains(accessors, method =>
            method.Name == "<_inner>k__AcaciaAggregateSet" &&
            method.DeclaringType is GenericInstanceType);
        MethodReference outerGetter = Assert.Single(accessors, method =>
            method.Name == "<_outer>k__AcaciaAggregateGet");
        MethodReference innerSetter = Assert.Single(accessors, method =>
            method.Name == "<_inner>k__AcaciaAggregateSet");
        GenericParameter outerReturn = Assert.IsType<GenericParameter>(outerGetter.ReturnType);
        GenericParameter innerArgument = Assert.IsType<GenericParameter>(
            Assert.Single(innerSetter.Parameters).ParameterType);
        Assert.Equal(GenericParameterType.Type, outerReturn.Type);
        Assert.Equal(GenericParameterType.Type, innerArgument.Type);
        Assert.All(accessors, method => Assert.DoesNotContain(
            "diagnostic-only", method.DeclaringType.FullName, StringComparison.Ordinal));

        var loadContext = new AssemblyLoadContext(
            "acacia-nested-generic-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type openNested = Assert.Single(runtimeAssembly.GetTypes(), type =>
                type.Name == "Inner`1" &&
                type.DeclaringType?.Name == "AggregateGenericOuter`1");
            Type[] genericArguments = openNested.GetGenericArguments();
            Assert.Equal(2, genericArguments.Length);
            Type closedNested = openNested.MakeGenericType(typeof(int), typeof(string));
            object instance = Activator.CreateInstance(closedNested)!;
            System.Reflection.MethodInfo outerSetter = closedNested.GetMethod(
                "<_outer>k__AcaciaAggregateSet",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            System.Reflection.MethodInfo outerRuntimeGetter = closedNested.GetMethod(
                "<_outer>k__AcaciaAggregateGet",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            System.Reflection.MethodInfo innerRuntimeSetter = closedNested.GetMethod(
                "<_inner>k__AcaciaAggregateSet",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            System.Reflection.MethodInfo innerRuntimeGetter = closedNested.GetMethod(
                "<_inner>k__AcaciaAggregateGet",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            outerSetter.Invoke(instance, new object[] { 37 });
            innerRuntimeSetter.Invoke(instance, new object[] { "closed" });
            Assert.Equal(37, outerRuntimeGetter.Invoke(instance, null));
            Assert.Equal("closed", innerRuntimeGetter.Invoke(instance, null));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void SchemaV1_explicit_struct_constructor_is_used_for_every_decode_shape()
    {
        var dll = StageAggregateCompilerFixture(AggregateCtorManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateCtorScriptFqn);
        MethodDefinition topGetter = script.Properties.Single(
            property => property.Name == "Top").GetMethod;
        MethodDefinition nestedGetter = script.Properties.Single(
            property => property.Name == "Root").GetMethod;
        MethodDefinition roleDecode = Assert.Single(script.Methods, method =>
            method.Name.EndsWith("k__AggregateDecode", StringComparison.Ordinal));

        Assert.Contains(topGetter.Body.Instructions, IsAggregateCtorStateNewobj);
        Assert.Contains(nestedGetter.Body.Instructions, IsAggregateCtorStateNewobj);
        Assert.Contains(roleDecode.Body.Instructions, IsAggregateCtorStateNewobj);
        Assert.DoesNotContain(topGetter.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Initobj &&
            instruction.Operand is TypeReference type &&
            type.FullName.EndsWith("AggregateCtorState", StringComparison.Ordinal));
        Assert.DoesNotContain(nestedGetter.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Initobj &&
            instruction.Operand is TypeReference type &&
            type.FullName.EndsWith("AggregateCtorState", StringComparison.Ordinal));
        Assert.DoesNotContain(roleDecode.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Initobj &&
            instruction.Operand is TypeReference type &&
            type.FullName.EndsWith("AggregateCtorState", StringComparison.Ordinal));
    }

    [Fact]
    public void SchemaV1_identical_inherited_aggregate_root_plans_are_woven_once()
    {
        var dll = StageAggregateCompilerFixture(AggregateSharedRootManifest(incompatible: false));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition baseScript = woven.MainModule.GetType(AggregateSharedRootBaseScriptFqn);
        Assert.DoesNotContain(baseScript.Fields, field => field.Name == "Settings");
        PropertyDefinition property = Assert.Single(
            baseScript.Properties, candidate => candidate.Name == "Settings");
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "BeginAggregateRootWrite"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "StageValue"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "CommitAggregateRootWrite"));
    }

    [Fact]
    public void SchemaV1_incompatible_inherited_aggregate_root_plans_are_rejected()
    {
        var dll = StageAggregateCompilerFixture(AggregateSharedRootManifest(incompatible: true));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("incompatible flattened storage layouts", error.Message);
        Assert.Contains(AggregateSharedRootScriptAFqn, error.Message);
        Assert.Contains(AggregateSharedRootScriptBFqn, error.Message);
    }

    [Fact]
    public void SchemaV1_hidden_aggregate_hierarchy_field_is_rejected_as_ambiguous()
    {
        var dll = StageAggregateCompilerFixture(AggregateHiddenManifest());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ambiguous", error.Message);
        Assert.Contains("hide one another", error.Message);
        Assert.Contains("AggregateHiddenDerived", error.Message);
        Assert.Contains("AggregateHiddenBase", error.Message);
    }

    [Fact]
    public void SchemaV1_nonserialized_hidden_field_does_not_mask_serialized_base_field()
    {
        var dll = StageAggregateCompilerFixture(AggregateHiddenManifest(
            AggregateNonSerializedHiddenScriptFqn,
            "Acacia.Weaver.TestFixtures.AggregateNonSerializedHiddenDerived"));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition baseType = woven.MainModule.GetType(
            "Acacia.Weaver.TestFixtures.AggregateHiddenBase");
        TypeDefinition derivedType = woven.MainModule.GetType(
            "Acacia.Weaver.TestFixtures.AggregateNonSerializedHiddenDerived");
        Assert.Contains(baseType.Methods, method =>
            method.Name == "<Value>k__AcaciaAggregateGet");
        Assert.DoesNotContain(derivedType.Methods, method =>
            method.Name == "<Value>k__AcaciaAggregateGet");
        TypeDefinition script = woven.MainModule.GetType(AggregateNonSerializedHiddenScriptFqn);
        Assert.Single(script.Properties, property => property.Name == "Settings");
    }

    [Fact]
    public void SchemaV1_valid_fixed_rid_contract_weaves_script_accessor_and_reference_shell()
    {
        var dll = StageAggregateCompilerFixture(DirectReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Payload");
        PropertyDefinition scriptProperty = Assert.Single(
            script.Properties,
            property => property.Name == "Payload");
        Assert.Equal(
            1,
            CountCalls(scriptProperty.GetMethod.Body.Instructions, "ReadSerializedReferenceField"));
        Assert.Equal(
            1,
            CountCalls(scriptProperty.SetMethod.Body.Instructions, "WriteSerializedReferenceField"));

        TypeDefinition reference = woven.MainModule.GetType(ReferenceImplementationType);
        Assert.Contains(reference.Interfaces, implementation =>
            implementation.InterfaceType.FullName == "Acacia.Engine.IAcaciaReferenceObject");
        Assert.Contains(reference.Fields, field =>
            field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
        MethodDefinition capture = reference.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload");
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "BeginPayload"));
        Assert.Contains(reference.Methods, method => method.Name == "ClearAcaciaReferenceScratch");
    }

    [Fact]
    public void SchemaV1_nested_fixed_rid_uses_one_generalized_aggregate_root_batch()
    {
        var dll = StageAggregateCompilerFixture(NestedFixedReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Holder");
        PropertyDefinition holder = script.Properties.Single(
            property => property.Name == "Holder");
        Assert.Equal(
            1,
            CountCalls(holder.SetMethod.Body.Instructions, "StageSerializedReference"));
        Assert.Equal(
            1,
            CountCalls(holder.SetMethod.Body.Instructions, "CommitAggregateRootWrite"));
    }

    [Fact]
    public void SchemaV1_nested_direct_reference_list_uses_generalized_aggregate_root_batch()
    {
        var dll = StageAggregateCompilerFixture(NestedDirectReferenceListManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(
            script.Fields,
            field => field.Name == "CollectionHolder");
        PropertyDefinition holder = script.Properties.Single(
            property => property.Name == "CollectionHolder");
        Assert.Equal(
            1,
            CountCalls(
                holder.SetMethod.Body.Instructions,
                "StageListSerializedReferences"));
        Assert.Equal(
            1,
            CountCalls(holder.SetMethod.Body.Instructions, "CommitAggregateRootWrite"));
    }

    [Fact]
    public void SchemaV1_reference_shell_moves_fixed_scratch_into_exact_native_accessors()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition reference = woven.MainModule.GetType(StatefulReferenceImplementationType);
        FieldDefinition countScratch = reference.Fields.Single(field =>
            field.Name == "<Count>k__AcaciaReferenceScratch");
        FieldDefinition nextScratch = reference.Fields.Single(field =>
            field.Name == "<Next>k__AcaciaReferenceScratch");
        Assert.True(countScratch.IsNotSerialized);
        Assert.True(nextScratch.IsNotSerialized);

        PropertyDefinition count = reference.Properties.Single(property => property.Name == "Count");
        Assert.Equal(1, CountCalls(count.GetMethod.Body.Instructions, "ReadFixedValue"));
        Assert.Equal(1, CountCalls(count.SetMethod.Body.Instructions, "WriteFixedValue"));
        PropertyDefinition next = reference.Properties.Single(property => property.Name == "Next");
        Assert.Equal(1, CountCalls(next.GetMethod.Body.Instructions, "ReadReferenceField"));
        Assert.Equal(1, CountCalls(next.SetMethod.Body.Instructions, "WriteReferenceField"));

        MethodDefinition capture = reference.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload");
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteFixedValue"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteFixedReference"));
        MethodDefinition clear = reference.Methods.Single(method =>
            method.Name == "ClearAcaciaReferenceScratch");
        Assert.Equal(2, clear.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Initobj));

        MethodDefinition constructor = reference.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic);
        Assert.Contains(constructor.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Stfld &&
            ReferenceEquals((instruction.Operand as FieldReference)?.Resolve(), countScratch));
        MethodDefinition readCount = reference.Methods.Single(method => method.Name == "ReadCount");
        Assert.Equal(1, CountCalls(readCount.Body.Instructions, "get_Count"));
        Assert.DoesNotContain(readCount.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Ldfld &&
            ReferenceEquals((instruction.Operand as FieldReference)?.Resolve(), countScratch));
    }
}
