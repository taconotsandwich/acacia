namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    // ------------------------------------------------------------------
    // Tier 4.5 — Dictionary<TKey,TValue> and HashSet<T> live views
    // ------------------------------------------------------------------

    private const string CollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.SynthesizedCollectionScript";
    private const string DictionaryOpenTypeFullName = "System.Collections.Generic.Dictionary`2";
    private const string DictionaryEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/Enumerator";
    private const string DictionaryKeyCollectionFullName =
        "System.Collections.Generic.Dictionary`2/KeyCollection";
    private const string DictionaryValueCollectionFullName =
        "System.Collections.Generic.Dictionary`2/ValueCollection";
    private const string DictionaryKeyEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/KeyCollection/Enumerator";
    private const string DictionaryValueEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/ValueCollection/Enumerator";
    private const string HashSetOpenTypeFullName = "System.Collections.Generic.HashSet`1";
    private const string HashSetEnumeratorFullName = "System.Collections.Generic.HashSet`1/Enumerator";
    private const string MathCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.SynthesizedMathCollectionScript";
    private const string AggregateCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateCollectionScript";
    private const string AggregateRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateRootScript";
    private const string AggregateAliasMutationScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateAliasMutationScript";
    private const string AggregateIntermediateCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateIntermediateCollectionScript";
    private const string AggregateStructRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateStructRootScript";
    private const string PrivateCtorAggregateRootScriptFqn =
        "Acacia.Weaver.TestFixtures.PrivateCtorAggregateRootScript";
    private const string AggregateInheritedRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateInheritedRootScript";
    private const string AggregateBranchMutationScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateBranchMutationScript";
    private const string AggregateRefEscapeScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateRefEscapeScript";
    private const string AggregateByValueEscapeScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateByValueEscapeScript";
    private const string AggregateAliasReturnScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateAliasReturnScript";
    private const string AggregateNestedGenericScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateNestedGenericScript";
    private const string AggregateCtorScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateCtorScript";
    private const string AggregateSharedRootBaseScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootBaseScript";
    private const string AggregateSharedRootScriptAFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootScriptA";
    private const string AggregateSharedRootScriptBFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootScriptB";
    private const string AggregateHiddenScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateHiddenScript";
    private const string AggregateNonSerializedHiddenScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateNonSerializedHiddenScript";

    public enum CollectionFixtureFlaw
    {
        None,
        DictionaryLdflda,
        SetLdflda,
        ConcreteDictionarySink,
        ConcreteProjectionSink,
        CollectionsMarshal,
        CustomComparer,
        UnsupportedMember,
        ObjectSink,
        ReferenceEqualsNull,
        GetType,
        SetObjectSink,
        MixedProjectionProducer,
        MixedDictionaryEnumeratorProducer,
        MixedSetEnumeratorProducer,
        MixedCompoundDictionaryLocal,
        CompoundDictionaryLocalAddress,
    }
}
