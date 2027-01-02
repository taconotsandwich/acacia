using Mono.Cecil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    [Fact]
    public void Tier45_weave_rewrites_dictionary_and_set_fields_to_live_views()
    {
        var dll = BuildTier45CollectionFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(CollectionScriptFqn);
        Assert.NotNull(type);
        Assert.DoesNotContain(type.Fields, f => f.Name is "Lookup" or "Names" or "Seen");
        Assert.Single(type.Fields, f => f.Name == "<Lookup>k__DictionaryShimCache");
        Assert.Single(type.Fields, f => f.Name == "<Names>k__DictionaryShimCache");
        Assert.Single(type.Fields, f => f.Name == "<Seen>k__HashSetShimCache");
        Assert.DoesNotContain(type.Fields, f =>
            f.Name is "AssetLookup" or "NodeLookup" or "CameraLookup" or "AssetSet" or "NodeSet" or "CameraSet"
        );

        var dictionaryGetter = Assert.Single(type.Methods, m => m.Name == "<Lookup>k__DictionaryShim");
        var dictionarySetAll = Assert.Single(type.Methods, m => m.Name == "<Lookup>k__DictionarySetAll");
        var setGetter = Assert.Single(type.Methods, m => m.Name == "<Seen>k__HashSetShim");
        var setSetAll = Assert.Single(type.Methods, m => m.Name == "<Seen>k__HashSetSetAll");
        Assert.Equal(1, CountCalls(dictionaryGetter.Body.Instructions, "CreateDictionaryShim"));
        Assert.Equal(1, CountCalls(dictionarySetAll.Body.Instructions, "WriteWholeDictionaryValue"));
        Assert.Equal(1, CountCalls(setGetter.Body.Instructions, "CreateHashSetShim"));
        Assert.Equal(1, CountCalls(setSetAll.Body.Instructions, "WriteWholeHashSetValue"));
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<AssetLookup>k__DictionaryShim").Body.Instructions,
                "CreateAssetRefDictionaryShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<NodeLookup>k__DictionaryShim").Body.Instructions,
                "CreateNodeRefDictionaryShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<CameraLookup>k__DictionaryShim").Body.Instructions,
                "CreateComponentRefDictionaryShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<AssetSet>k__HashSetShim").Body.Instructions,
                "CreateAssetRefHashSetShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<NodeSet>k__HashSetShim").Body.Instructions,
                "CreateNodeRefHashSetShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<CameraSet>k__HashSetShim").Body.Instructions,
                "CreateComponentRefHashSetShim"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<AssetLookup>k__DictionarySetAll").Body.Instructions,
                "WriteWholeDictionaryAssetRefs"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<NodeLookup>k__DictionarySetAll").Body.Instructions,
                "WriteWholeDictionaryNodeRefs"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<CameraLookup>k__DictionarySetAll").Body.Instructions,
                "WriteWholeDictionaryComponentRefs"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<AssetSet>k__HashSetSetAll").Body.Instructions,
                "WriteWholeHashSetAssetRefs"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<NodeSet>k__HashSetSetAll").Body.Instructions,
                "WriteWholeHashSetNodeRefs"
            )
        );
        Assert.Equal(
            1,
            CountCalls(
                type.Methods.Single(m => m.Name == "<CameraSet>k__HashSetSetAll").Body.Instructions,
                "WriteWholeHashSetComponentRefs"
            )
        );

        var exercise = type.Methods.Single(m => m.Name == "Exercise");
        Assert.DoesNotContain(exercise.Body.Instructions, instruction =>
            instruction.Operand is MethodReference method
            && method.DeclaringType.Resolve()?.FullName
                is DictionaryOpenTypeFullName
                    or DictionaryEnumeratorFullName
                    or DictionaryKeyCollectionFullName
                    or DictionaryValueCollectionFullName
                    or DictionaryKeyEnumeratorFullName
                    or DictionaryValueEnumeratorFullName
                    or HashSetOpenTypeFullName
                    or HashSetEnumeratorFullName
        );

        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName
            == "Acacia.Engine.CompilerServices.AcaciaScriptDictionary`2/Enumerator"
        );
        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName
            == "Acacia.Engine.CompilerServices.AcaciaScriptDictionary`2/KeyCollection/Enumerator"
        );
        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName
            == "Acacia.Engine.CompilerServices.AcaciaScriptDictionary`2/ValueCollection/Enumerator"
        );
        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName
            == "Acacia.Engine.CompilerServices.AcaciaScriptDictionary`2/KeyCollection"
        );
        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName
            == "Acacia.Engine.CompilerServices.AcaciaScriptHashSet`1/Enumerator"
        );

        var table = Assert.Single(type.CustomAttributes, a =>
            a.AttributeType.FullName == "Acacia.Engine.CompilerServices.AcaciaWovenFieldsAttribute"
        );
        string encoded = Assert.IsType<string>(table.ConstructorArguments[2].Value);
        Assert.Contains(":Lookup:0:0:242", encoded);
        Assert.Contains(":Names:0:0:242", encoded);
        Assert.Contains(":Seen:0:0:243", encoded);
    }

    [Fact]
    public void Tier46_weave_rewrites_dictionary_compound_indexers()
    {
        var dll = BuildTier45CollectionFixtureAssembly(withCompoundIndexers: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(CollectionScriptFqn);
        var spilled = type.Methods.Single(m => m.Name == "DictionaryCompoundSpill");
        Assert.Contains(spilled.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName == "Acacia.Engine.CompilerServices.AcaciaScriptDictionary`2"
        );

        foreach (
            string methodName in new[]
            {
                "DictionaryCompoundSpill",
                "DictionaryPrefixIncrement",
                "DictionaryPostfixIncrement",
            }
        )
        {
            var method = type.Methods.Single(m => m.Name == methodName);
            Assert.DoesNotContain(method.Body.Instructions, instruction =>
                instruction.Operand is MethodReference reference
                && reference.DeclaringType.Resolve()?.FullName == DictionaryOpenTypeFullName
            );
            Assert.Equal(1, CountCalls(method.Body.Instructions, "<Names>k__DictionaryShim"));
            Assert.Equal(1, CountCalls(method.Body.Instructions, "get_Item"));
            Assert.Equal(1, CountCalls(method.Body.Instructions, "set_Item"));
        }
    }

    [Fact]
    public void Tier45_woven_dictionary_and_set_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            return;
        }

        var unwoven = BuildTier45CollectionFixtureAssembly();
        var woven = BuildTier45CollectionFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));
        var introduced = RunIlVerify(ilverify, woven).Except(RunIlVerify(ilverify, unwoven)).ToList();
        Assert.Empty(introduced);
    }

    [Fact]
    public void Tier46_compound_indexer_rewrites_are_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            return;
        }

        var listUnwoven = BuildTier4ListFixtureAssembly(
            ListFixtureFlaw.None,
            stringElement: false,
            withCompoundIndexers: true
        );
        var listWoven = BuildTier4ListFixtureAssembly(
            ListFixtureFlaw.None,
            stringElement: false,
            withCompoundIndexers: true
        );
        Weaver.Run(new WeaveOptions(listWoven, ReferencePaths));
        Assert.Empty(RunIlVerify(ilverify, listWoven).Except(RunIlVerify(ilverify, listUnwoven)));

        var dictionaryUnwoven = BuildTier45CollectionFixtureAssembly(withCompoundIndexers: true);
        var dictionaryWoven = BuildTier45CollectionFixtureAssembly(withCompoundIndexers: true);
        Weaver.Run(new WeaveOptions(dictionaryWoven, ReferencePaths));
        Assert.Empty(RunIlVerify(ilverify, dictionaryWoven).Except(RunIlVerify(ilverify, dictionaryUnwoven)));
    }

    [Fact]
    public void Tier45_dictionary_manifest_requires_explicit_key_tag()
    {
        var dll = BuildTier45CollectionFixtureAssembly(omitDictionaryKeyTag: true);
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("missing required property 'keyTag'", error.Message);
    }

    [Fact]
    public void Tier45_set_manifest_requires_explicit_element_tag()
    {
        var dll = BuildTier45CollectionFixtureAssembly(omitSetElementTag: true);
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("missing required property 'elementTag'", error.Message);
    }

    [Fact]
    public void Tier45_dictionary_manifest_rejects_undefined_key_tag()
    {
        var dll = BuildTier45CollectionFixtureAssembly(dictionaryKeyTag: 23);
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported key tag 23", error.Message);
    }

    [Fact]
    public void Tier45_dictionary_manifest_rejects_value_tag_holes()
    {
        var dll = BuildTier45CollectionFixtureAssembly(dictionaryValueTag: 23);
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported value tag 23", error.Message);
    }

    [Fact]
    public void Tier45_dictionary_manifest_rejects_value_type_skew()
    {
        var dll = BuildTier45CollectionFixtureAssembly(dictionaryValueTag: 1);
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("compiled value type 'System.String'", error.Message);
        Assert.Contains("maps to tag 16", error.Message);
    }

    [Fact]
    public void Tier45_set_manifest_rejects_undefined_element_tag()
    {
        var dll = BuildTier45CollectionFixtureAssembly(setElementTag: 23);
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported element tag 23", error.Message);
    }

    [Fact]
    public void Tier45_set_manifest_rejects_element_type_skew()
    {
        var dll = BuildTier45CollectionFixtureAssembly(setElementTag: 16);
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("compiled element type 'System.Int32'", error.Message);
        Assert.Contains("maps to tag 1", error.Message);
    }

    [Theory]
    [InlineData(CollectionFixtureFlaw.DictionaryLdflda, "managed address")]
    [InlineData(CollectionFixtureFlaw.SetLdflda, "managed address")]
    [InlineData(CollectionFixtureFlaw.ConcreteDictionarySink, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.ConcreteProjectionSink, "Keys")]
    [InlineData(CollectionFixtureFlaw.CollectionsMarshal, "CollectionsMarshal")]
    [InlineData(CollectionFixtureFlaw.CustomComparer, "custom comparer")]
    [InlineData(CollectionFixtureFlaw.UnsupportedMember, "no live-view equivalent")]
    [InlineData(CollectionFixtureFlaw.ObjectSink, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.ReferenceEqualsNull, "System.Object::ReferenceEquals")]
    [InlineData(CollectionFixtureFlaw.GetType, "System.Object::GetType")]
    [InlineData(CollectionFixtureFlaw.SetObjectSink, "concrete HashSet")]
    [InlineData(CollectionFixtureFlaw.MixedProjectionProducer, "mixed or non-woven projection producers")]
    [InlineData(CollectionFixtureFlaw.MixedDictionaryEnumeratorProducer, "mixed or non-woven collection producers")]
    [InlineData(CollectionFixtureFlaw.MixedSetEnumeratorProducer, "mixed or non-woven collection producers")]
    [InlineData(CollectionFixtureFlaw.MixedCompoundDictionaryLocal, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.CompoundDictionaryLocalAddress, "concrete Dictionary")]
    public void Tier45_collection_misuse_is_rejected_loudly(CollectionFixtureFlaw flaw, string expected)
    {
        var dll = BuildTier45CollectionFixtureAssembly(flaw: flaw);
        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
        Assert.Contains(CollectionScriptFqn, error.Message);
    }
}
