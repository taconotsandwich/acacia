using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private sealed class WeaveApi
    {
        public WeaveApi(ModuleDefinition module)
        {
            ReadFixedField = ResolveScriptMethod(module, "ReadFixedField");
            WriteFixedField = ResolveScriptMethod(module, "WriteFixedField");

            WovenFieldsAttributeCtor = ResolveWovenFieldsAttributeCtor(module);

            // The reference-materialization helpers on AcaciaScript. Resolved
            // whenever an assembly is woven; a reference field routes its accessors
            // through the matching helper. Only ever invoked for a ref field, so a
            // value-only weave never touches these beyond resolving them.
            ReadAssetRefField = ResolveScriptMethod(module, "ReadAssetRefField");
            WriteAssetRefField = ResolveScriptMethod(module, "WriteAssetRefField");
            ReadNodeRefField = ResolveScriptMethod(module, "ReadNodeRefField");
            WriteNodeRefField = ResolveScriptMethod(module, "WriteNodeRefField");
            ReadComponentRefField = ResolveScriptMethod(module, "ReadComponentRefField");
            WriteComponentRefField = ResolveScriptMethod(module, "WriteComponentRefField");
            ReadSerializedReferenceField = ResolveScriptMethod(module, "ReadSerializedReferenceField");
            WriteSerializedReferenceField = ResolveScriptMethod(module, "WriteSerializedReferenceField");

            // The string-field accessors and the cache struct that backs them.
            // Resolved eagerly like the reference helpers; a string weave threads
            // the cache field by reference through these two calls.
            ReadStringField = ResolveScriptMethod(module, "ReadStringField");
            WriteStringField = ResolveScriptMethod(module, "WriteStringField");
            TypeDefinition cacheType = ResolveEngineType(module, ScriptStringFieldCacheFullName, out bool cacheLocal);
            ScriptStringFieldCache = cacheLocal ? cacheType : module.ImportReference(cacheType);

            // The woven single-dimension array element/length/whole-array helpers.
            // The value helpers are open generic over the element type; the string
            // helpers and the length probe are non-generic. Resolved eagerly; a weave
            // with no array fields simply never emits a call to them.
            ReadArrayLength = ResolveScriptMethod(module, "ReadArrayLength");
            ReadArrayElementValue = ResolveScriptMethod(module, "ReadArrayElementValue");
            WriteArrayElementValue = ResolveScriptMethod(module, "WriteArrayElementValue");
            ReadArrayElementString = ResolveScriptMethod(module, "ReadArrayElementString");
            WriteArrayElementString = ResolveScriptMethod(module, "WriteArrayElementString");
            WriteArrayValue = ResolveScriptMethod(module, "WriteArrayValue");
            WriteArrayStringValue = ResolveScriptMethod(module, "WriteArrayStringValue");

            // Reference-element array accessors. The AssetRef reads/writes and the
            // per-element AssetRef write are generic over the element's asset type; the
            // Node/Component per-element writes are non-generic (assignability covers the
            // element), while the reads are generic over the element type. The whole-array
            // ref writers take the strongly-typed source array (covariance carries refs).
            ReadArrayElementAssetRef = ResolveScriptMethod(module, "ReadArrayElementAssetRef");
            WriteArrayElementAssetRef = ResolveScriptMethod(module, "WriteArrayElementAssetRef");
            ReadArrayElementNode = ResolveScriptMethod(module, "ReadArrayElementNode");
            WriteArrayElementNodeRef = ResolveScriptMethod(module, "WriteArrayElementNodeRef");
            ReadArrayElementComponent = ResolveScriptMethod(module, "ReadArrayElementComponent");
            WriteArrayElementComponentRef = ResolveScriptMethod(module, "WriteArrayElementComponentRef");
            WriteArrayAssetRefValue = ResolveScriptMethod(module, "WriteArrayAssetRefValue");
            WriteArrayNodeRefValue = ResolveScriptMethod(module, "WriteArrayNodeRefValue");
            WriteArrayComponentRefValue = ResolveScriptMethod(module, "WriteArrayComponentRefValue");
            ReadSerializedReferenceArrayElement = ResolveScriptMethod(module, "ReadSerializedReferenceArrayElement");
            WriteSerializedReferenceArrayElement = ResolveScriptMethod(module, "WriteSerializedReferenceArrayElement");
            WriteWholeSerializedReferenceArray = ResolveScriptMethod(module, "WriteWholeSerializedReferenceArray");
            ReadReferenceAggregateArrayLength = ResolveScriptMethod(module, "ReadReferenceAggregateArrayLength");
            ReadReferenceAggregateArrayElement = ResolveScriptMethod(module, "ReadReferenceAggregateArrayElement");
            WriteReferenceAggregateArrayElement = ResolveScriptMethod(module, "WriteReferenceAggregateArrayElement");
            WriteWholeReferenceAggregateArray = ResolveScriptMethod(module, "WriteWholeReferenceAggregateArray");
            ReadAggregateArrayElement = ResolveScriptMethod(module, "ReadAggregateArrayElement");
            WriteAggregateArrayElement = ResolveScriptMethod(module, "WriteAggregateArrayElement");
            WriteWholeAggregateArray = ResolveScriptMethod(module, "WriteWholeAggregateArray");
            IsDynamicCollectionNull = ResolveScriptMethod(module, "IsDynamicCollectionNull");

            BeginAggregateWrite = ResolveScriptStaticMethod(module, "BeginAggregateWrite");
            BeginAggregateRead = ResolveScriptStaticMethod(module, "BeginAggregateRead");
            BeginAggregateReferenceWrite = ResolveScriptStaticMethod(module, "BeginAggregateReferenceWrite");
            BeginAggregateReferenceRead = ResolveScriptStaticMethod(module, "BeginAggregateReferenceRead");
            AggregateFieldWriterDef = ResolveEngineType(
                module,
                "Acacia.Engine.CompilerServices.AggregateFieldWriter",
                out _
            );
            AggregateFieldReaderDef = ResolveEngineType(
                module,
                "Acacia.Engine.CompilerServices.AggregateFieldReader",
                out _
            );
            AggregateWriterWrite = ImportNestedMethod(module, AggregateFieldWriterDef, "Write");
            AggregateWriterWriteAssetRef = ImportNestedMethod(module, AggregateFieldWriterDef, "WriteAssetRef");
            AggregateWriterWriteNode = ImportNestedMethod(module, AggregateFieldWriterDef, "WriteNode");
            AggregateWriterWriteComponent = ImportNestedMethod(module, AggregateFieldWriterDef, "WriteComponent");
            AggregateWriterWriteSerializedReference = ImportNestedMethod(
                module,
                AggregateFieldWriterDef,
                "WriteSerializedReference"
            );
            AggregateWriterFinish = ImportNestedMethod(module, AggregateFieldWriterDef, "Finish");
            AggregateWriterFinishReference = ImportNestedMethod(module, AggregateFieldWriterDef, "FinishReference");
            AggregateReaderRead = ImportNestedMethod(module, AggregateFieldReaderDef, "Read");
            AggregateReaderReadAssetRef = ImportNestedMethod(module, AggregateFieldReaderDef, "ReadAssetRef");
            AggregateReaderReadNode = ImportNestedMethod(module, AggregateFieldReaderDef, "ReadNode");
            AggregateReaderReadComponent = ImportNestedMethod(module, AggregateFieldReaderDef, "ReadComponent");
            AggregateReaderReadSerializedReference = ImportNestedMethod(
                module,
                AggregateFieldReaderDef,
                "ReadSerializedReference"
            );
            AggregateReaderFinish = ImportNestedMethod(module, AggregateFieldReaderDef, "Finish");

            BeginAggregateRootWrite = ResolveScriptMethod(module, "BeginAggregateRootWrite");
            CommitAggregateRootWrite = ResolveScriptMethod(module, "CommitAggregateRootWrite");
            AggregateRootWriteBatchDef = ResolveEngineType(
                module,
                "Acacia.Engine.CompilerServices.AggregateRootWriteBatch",
                out _
            );
            AggregateRootStageValue = ImportNestedMethod(module, AggregateRootWriteBatchDef, "StageValue");
            AggregateRootStageAssetRef = ImportNestedMethod(module, AggregateRootWriteBatchDef, "StageAssetRef");
            AggregateRootStageNodeRef = ImportNestedMethod(module, AggregateRootWriteBatchDef, "StageNodeRef");
            AggregateRootStageComponentRef = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageComponentRef"
            );
            AggregateRootStageSerializedReference = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageSerializedReference"
            );
            AggregateRootStageString = ImportNestedMethod(module, AggregateRootWriteBatchDef, "StageString");
            AggregateRootStageArrayValue = ImportNestedMethod(module, AggregateRootWriteBatchDef, "StageArrayValue");
            AggregateRootStageArrayStrings = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageArrayStrings"
            );
            AggregateRootStageArrayAssetRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageArrayAssetRefs"
            );
            AggregateRootStageArrayNodeRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageArrayNodeRefs"
            );
            AggregateRootStageArrayComponentRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageArrayComponentRefs"
            );
            AggregateRootStageArrayAggregate = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageArrayAggregate"
            );
            AggregateRootStageArrayReferenceAggregate = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageArrayReferenceAggregate"
            );
            AggregateRootStageArraySerializedReferences = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageArraySerializedReferences"
            );
            AggregateRootStageListValue = ImportNestedMethod(module, AggregateRootWriteBatchDef, "StageListValue");
            AggregateRootStageListStrings = ImportNestedMethod(module, AggregateRootWriteBatchDef, "StageListStrings");
            AggregateRootStageListAssetRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageListAssetRefs"
            );
            AggregateRootStageListNodeRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageListNodeRefs"
            );
            AggregateRootStageListComponentRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageListComponentRefs"
            );
            AggregateRootStageListAggregate = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageListAggregate"
            );
            AggregateRootStageListReferenceAggregate = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageListReferenceAggregate"
            );
            AggregateRootStageListSerializedReferences = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageListSerializedReferences"
            );
            AggregateRootStageDictionaryValue = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageDictionaryValue"
            );
            AggregateRootStageDictionaryAssetRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageDictionaryAssetRefs"
            );
            AggregateRootStageDictionaryNodeRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageDictionaryNodeRefs"
            );
            AggregateRootStageDictionaryComponentRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageDictionaryComponentRefs"
            );
            AggregateRootStageDictionaryAggregate = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageDictionaryAggregate"
            );
            AggregateRootStageDictionaryReferenceAggregate = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageDictionaryReferenceAggregate"
            );
            AggregateRootStageDictionarySerializedReferences = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageDictionarySerializedReferences"
            );
            AggregateRootStageHashSetValue = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageHashSetValue"
            );
            AggregateRootStageHashSetAssetRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageHashSetAssetRefs"
            );
            AggregateRootStageHashSetNodeRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageHashSetNodeRefs"
            );
            AggregateRootStageHashSetComponentRefs = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageHashSetComponentRefs"
            );
            AggregateRootStageHashSetAggregate = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageHashSetAggregate"
            );
            AggregateRootStageHashSetReferenceAggregate = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageHashSetReferenceAggregate"
            );
            AggregateRootStageHashSetSerializedReferences = ImportNestedMethod(
                module,
                AggregateRootWriteBatchDef,
                "StageHashSetSerializedReferences"
            );

            // The woven List<T> live view (AcaciaScriptList`1) and the AcaciaScript
            // helpers its shim getters and set-all forwarders call. The view type
            // definition drives member lookup, the interface closure, and the nested
            // struct enumerator; a weave with no list fields never emits a call.
            CreateListShim = ResolveScriptMethod(module, "CreateListShim");
            CreateAggregateListShim = ResolveScriptMethod(module, "CreateAggregateListShim");
            WriteWholeListValue = ResolveScriptMethod(module, "WriteWholeListValue");
            WriteWholeAggregateList = ResolveScriptMethod(module, "WriteWholeAggregateList");
            WriteWholeListStrings = ResolveScriptMethod(module, "WriteWholeListStrings");

            // Reference-element list shims. Each ref factory is generic over the element
            // type and bakes the tag plus the resolve/extract marshaling delegates, so its
            // getter emission passes only the field name. The whole-list ref writers are
            // generic over the element type and take (name, List<E>).
            CreateAssetRefListShim = ResolveScriptMethod(module, "CreateAssetRefListShim");
            CreateNodeRefListShim = ResolveScriptMethod(module, "CreateNodeRefListShim");
            CreateComponentRefListShim = ResolveScriptMethod(module, "CreateComponentRefListShim");
            CreateSerializedReferenceListShim = ResolveScriptMethod(module, "CreateSerializedReferenceListShim");
            CreateReferenceAggregateListShim = ResolveScriptMethod(module, "CreateReferenceAggregateListShim");
            WriteWholeListAssetRefs = ResolveScriptMethod(module, "WriteWholeListAssetRefs");
            WriteWholeListNodeRefs = ResolveScriptMethod(module, "WriteWholeListNodeRefs");
            WriteWholeListComponentRefs = ResolveScriptMethod(module, "WriteWholeListComponentRefs");
            WriteWholeSerializedReferenceList = ResolveScriptMethod(module, "WriteWholeSerializedReferenceList");
            WriteWholeReferenceAggregateList = ResolveScriptMethod(module, "WriteWholeReferenceAggregateList");
            TypeDefinition listViewDef = ResolveEngineType(module, AcaciaScriptListOpenTypeName, out _);
            AcaciaScriptListDef = listViewDef;
            AcaciaScriptListEnumeratorDef = listViewDef.NestedTypes.First(t => t.Name == "Enumerator");
            ListGetEnumerator = listViewDef.Methods.First(m =>
                m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0
            );

            var closure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(listViewDef, closure);
            ShimInterfaceClosure = closure;

            CreateDictionaryShim = ResolveScriptMethod(module, "CreateDictionaryShim");
            CreateAggregateDictionaryShim = ResolveScriptMethod(module, "CreateAggregateDictionaryShim");
            CreateAssetRefDictionaryShim = ResolveScriptMethod(module, "CreateAssetRefDictionaryShim");
            CreateNodeRefDictionaryShim = ResolveScriptMethod(module, "CreateNodeRefDictionaryShim");
            CreateComponentRefDictionaryShim = ResolveScriptMethod(module, "CreateComponentRefDictionaryShim");
            CreateSerializedReferenceDictionaryValueShim = ResolveScriptMethod(
                module,
                "CreateSerializedReferenceDictionaryValueShim"
            );
            CreateReferenceAggregateDictionaryValueShim = ResolveScriptMethod(
                module,
                "CreateReferenceAggregateDictionaryValueShim"
            );
            WriteWholeDictionaryValue = ResolveScriptMethod(module, "WriteWholeDictionaryValue");
            WriteWholeAggregateDictionary = ResolveScriptMethod(module, "WriteWholeAggregateDictionary");
            WriteWholeDictionaryAssetRefs = ResolveScriptMethod(module, "WriteWholeDictionaryAssetRefs");
            WriteWholeDictionaryNodeRefs = ResolveScriptMethod(module, "WriteWholeDictionaryNodeRefs");
            WriteWholeDictionaryComponentRefs = ResolveScriptMethod(module, "WriteWholeDictionaryComponentRefs");
            WriteWholeSerializedReferenceDictionary = ResolveScriptMethod(
                module,
                "WriteWholeSerializedReferenceDictionary"
            );
            WriteWholeReferenceAggregateDictionary = ResolveScriptMethod(
                module,
                "WriteWholeReferenceAggregateDictionary"
            );

            TypeDefinition dictionaryViewDef = ResolveEngineType(module, AcaciaScriptDictionaryOpenTypeName, out _);
            AcaciaScriptDictionaryDef = dictionaryViewDef;
            AcaciaScriptDictionaryEnumeratorDef = dictionaryViewDef.NestedTypes.First(t => t.Name == "Enumerator");
            AcaciaScriptDictionaryKeyCollectionDef = dictionaryViewDef.NestedTypes.First(t =>
                t.Name == "KeyCollection"
            );
            AcaciaScriptDictionaryValueCollectionDef = dictionaryViewDef.NestedTypes.First(t =>
                t.Name == "ValueCollection"
            );
            AcaciaScriptDictionaryKeyEnumeratorDef = AcaciaScriptDictionaryKeyCollectionDef.NestedTypes.First(t =>
                t.Name == "Enumerator"
            );
            AcaciaScriptDictionaryValueEnumeratorDef = AcaciaScriptDictionaryValueCollectionDef.NestedTypes.First(t =>
                t.Name == "Enumerator"
            );
            DictionaryGetEnumerator = dictionaryViewDef.Methods.First(m =>
                m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0
            );
            DictionaryKeyGetEnumerator = AcaciaScriptDictionaryKeyCollectionDef.Methods.First(m =>
                m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0
            );
            DictionaryValueGetEnumerator = AcaciaScriptDictionaryValueCollectionDef.Methods.First(m =>
                m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0
            );

            var dictionaryClosure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(dictionaryViewDef, dictionaryClosure);
            DictionaryShimInterfaceClosure = dictionaryClosure;
            var dictionaryKeyClosure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(AcaciaScriptDictionaryKeyCollectionDef, dictionaryKeyClosure);
            DictionaryKeyInterfaceClosure = dictionaryKeyClosure;
            var dictionaryValueClosure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(AcaciaScriptDictionaryValueCollectionDef, dictionaryValueClosure);
            DictionaryValueInterfaceClosure = dictionaryValueClosure;

            CreateHashSetShim = ResolveScriptMethod(module, "CreateHashSetShim");
            CreateAggregateHashSetShim = ResolveScriptMethod(module, "CreateAggregateHashSetShim");
            CreateAssetRefHashSetShim = ResolveScriptMethod(module, "CreateAssetRefHashSetShim");
            CreateNodeRefHashSetShim = ResolveScriptMethod(module, "CreateNodeRefHashSetShim");
            CreateComponentRefHashSetShim = ResolveScriptMethod(module, "CreateComponentRefHashSetShim");
            CreateSerializedReferenceHashSetShim = ResolveScriptMethod(module, "CreateSerializedReferenceHashSetShim");
            CreateReferenceAggregateHashSetShim = ResolveScriptMethod(module, "CreateReferenceAggregateHashSetShim");
            WriteWholeHashSetValue = ResolveScriptMethod(module, "WriteWholeHashSetValue");
            WriteWholeAggregateHashSet = ResolveScriptMethod(module, "WriteWholeAggregateHashSet");
            WriteWholeHashSetAssetRefs = ResolveScriptMethod(module, "WriteWholeHashSetAssetRefs");
            WriteWholeHashSetNodeRefs = ResolveScriptMethod(module, "WriteWholeHashSetNodeRefs");
            WriteWholeHashSetComponentRefs = ResolveScriptMethod(module, "WriteWholeHashSetComponentRefs");
            WriteWholeSerializedReferenceHashSet = ResolveScriptMethod(module, "WriteWholeSerializedReferenceHashSet");
            WriteWholeReferenceAggregateHashSet = ResolveScriptMethod(module, "WriteWholeReferenceAggregateHashSet");

            TypeDefinition hashSetViewDef = ResolveEngineType(module, AcaciaScriptHashSetOpenTypeName, out _);
            AcaciaScriptHashSetDef = hashSetViewDef;
            AcaciaScriptHashSetEnumeratorDef = hashSetViewDef.NestedTypes.First(t => t.Name == "Enumerator");
            HashSetGetEnumerator = hashSetViewDef.Methods.First(m =>
                m.Name == "GetEnumerator" && !m.IsStatic && m.Parameters.Count == 0
            );
            var hashSetClosure = new HashSet<string>(System.StringComparer.Ordinal);
            CollectInterfaceClosure(hashSetViewDef, hashSetClosure);
            HashSetShimInterfaceClosure = hashSetClosure;
        }

        public MethodReference ReadFixedField { get; }
        public MethodReference WriteFixedField { get; }
        public MethodReference WovenFieldsAttributeCtor { get; }
        public MethodReference ReadAssetRefField { get; }
        public MethodReference WriteAssetRefField { get; }
        public MethodReference ReadNodeRefField { get; }
        public MethodReference WriteNodeRefField { get; }
        public MethodReference ReadComponentRefField { get; }
        public MethodReference WriteComponentRefField { get; }
        public MethodReference ReadSerializedReferenceField { get; }
        public MethodReference WriteSerializedReferenceField { get; }
        public MethodReference ReadStringField { get; }
        public MethodReference WriteStringField { get; }
        public TypeReference ScriptStringFieldCache { get; }
        public MethodReference ReadArrayLength { get; }
        public MethodReference ReadArrayElementValue { get; }
        public MethodReference WriteArrayElementValue { get; }
        public MethodReference ReadArrayElementString { get; }
        public MethodReference WriteArrayElementString { get; }
        public MethodReference WriteArrayValue { get; }
        public MethodReference WriteArrayStringValue { get; }
        public MethodReference ReadArrayElementAssetRef { get; }
        public MethodReference WriteArrayElementAssetRef { get; }
        public MethodReference ReadArrayElementNode { get; }
        public MethodReference WriteArrayElementNodeRef { get; }
        public MethodReference ReadArrayElementComponent { get; }
        public MethodReference WriteArrayElementComponentRef { get; }
        public MethodReference WriteArrayAssetRefValue { get; }
        public MethodReference WriteArrayNodeRefValue { get; }
        public MethodReference WriteArrayComponentRefValue { get; }
        public MethodReference ReadSerializedReferenceArrayElement { get; }
        public MethodReference WriteSerializedReferenceArrayElement { get; }
        public MethodReference WriteWholeSerializedReferenceArray { get; }
        public MethodReference ReadReferenceAggregateArrayLength { get; }
        public MethodReference ReadReferenceAggregateArrayElement { get; }
        public MethodReference WriteReferenceAggregateArrayElement { get; }
        public MethodReference WriteWholeReferenceAggregateArray { get; }
        public MethodReference ReadAggregateArrayElement { get; }
        public MethodReference WriteAggregateArrayElement { get; }
        public MethodReference WriteWholeAggregateArray { get; }
        public MethodReference IsDynamicCollectionNull { get; }
        public MethodReference BeginAggregateWrite { get; }
        public MethodReference BeginAggregateRead { get; }
        public MethodReference BeginAggregateReferenceWrite { get; }
        public MethodReference BeginAggregateReferenceRead { get; }
        public TypeDefinition AggregateFieldWriterDef { get; }
        public TypeDefinition AggregateFieldReaderDef { get; }
        public MethodReference AggregateWriterWrite { get; }
        public MethodReference AggregateWriterWriteAssetRef { get; }
        public MethodReference AggregateWriterWriteNode { get; }
        public MethodReference AggregateWriterWriteComponent { get; }
        public MethodReference AggregateWriterWriteSerializedReference { get; }
        public MethodReference AggregateWriterFinish { get; }
        public MethodReference AggregateWriterFinishReference { get; }
        public MethodReference AggregateReaderRead { get; }
        public MethodReference AggregateReaderReadAssetRef { get; }
        public MethodReference AggregateReaderReadNode { get; }
        public MethodReference AggregateReaderReadComponent { get; }
        public MethodReference AggregateReaderReadSerializedReference { get; }
        public MethodReference AggregateReaderFinish { get; }
        public MethodReference BeginAggregateRootWrite { get; }
        public MethodReference CommitAggregateRootWrite { get; }
        public TypeDefinition AggregateRootWriteBatchDef { get; }
        public MethodReference AggregateRootStageValue { get; }
        public MethodReference AggregateRootStageAssetRef { get; }
        public MethodReference AggregateRootStageNodeRef { get; }
        public MethodReference AggregateRootStageComponentRef { get; }
        public MethodReference AggregateRootStageSerializedReference { get; }
        public MethodReference AggregateRootStageString { get; }
        public MethodReference AggregateRootStageArrayValue { get; }
        public MethodReference AggregateRootStageArrayStrings { get; }
        public MethodReference AggregateRootStageArrayAssetRefs { get; }
        public MethodReference AggregateRootStageArrayNodeRefs { get; }
        public MethodReference AggregateRootStageArrayComponentRefs { get; }
        public MethodReference AggregateRootStageArrayAggregate { get; }
        public MethodReference AggregateRootStageArrayReferenceAggregate { get; }
        public MethodReference AggregateRootStageArraySerializedReferences { get; }
        public MethodReference AggregateRootStageListValue { get; }
        public MethodReference AggregateRootStageListStrings { get; }
        public MethodReference AggregateRootStageListAssetRefs { get; }
        public MethodReference AggregateRootStageListNodeRefs { get; }
        public MethodReference AggregateRootStageListComponentRefs { get; }
        public MethodReference AggregateRootStageListAggregate { get; }
        public MethodReference AggregateRootStageListReferenceAggregate { get; }
        public MethodReference AggregateRootStageListSerializedReferences { get; }
        public MethodReference AggregateRootStageDictionaryValue { get; }
        public MethodReference AggregateRootStageDictionaryAssetRefs { get; }
        public MethodReference AggregateRootStageDictionaryNodeRefs { get; }
        public MethodReference AggregateRootStageDictionaryComponentRefs { get; }
        public MethodReference AggregateRootStageDictionaryAggregate { get; }
        public MethodReference AggregateRootStageDictionaryReferenceAggregate { get; }
        public MethodReference AggregateRootStageDictionarySerializedReferences { get; }
        public MethodReference AggregateRootStageHashSetValue { get; }
        public MethodReference AggregateRootStageHashSetAssetRefs { get; }
        public MethodReference AggregateRootStageHashSetNodeRefs { get; }
        public MethodReference AggregateRootStageHashSetComponentRefs { get; }
        public MethodReference AggregateRootStageHashSetAggregate { get; }
        public MethodReference AggregateRootStageHashSetReferenceAggregate { get; }
        public MethodReference AggregateRootStageHashSetSerializedReferences { get; }
        public MethodReference CreateListShim { get; }
        public MethodReference CreateAggregateListShim { get; }
        public MethodReference WriteWholeListValue { get; }
        public MethodReference WriteWholeAggregateList { get; }
        public MethodReference WriteWholeListStrings { get; }
        public MethodReference CreateAssetRefListShim { get; }
        public MethodReference CreateNodeRefListShim { get; }
        public MethodReference CreateComponentRefListShim { get; }
        public MethodReference CreateSerializedReferenceListShim { get; }
        public MethodReference CreateReferenceAggregateListShim { get; }
        public MethodReference WriteWholeListAssetRefs { get; }
        public MethodReference WriteWholeListNodeRefs { get; }
        public MethodReference WriteWholeListComponentRefs { get; }
        public MethodReference WriteWholeSerializedReferenceList { get; }
        public MethodReference WriteWholeReferenceAggregateList { get; }

        /// <summary>The open <c>AcaciaScriptList`1</c> view definition (member lookup source).</summary>
        public TypeDefinition AcaciaScriptListDef { get; }

        /// <summary>The nested <c>AcaciaScriptList`1/Enumerator</c> struct definition.</summary>
        public TypeDefinition AcaciaScriptListEnumeratorDef { get; }

        /// <summary>The view's public struct-returning <c>GetEnumerator</c> a foreach binds to.</summary>
        public MethodDefinition ListGetEnumerator { get; }

        /// <summary>
        /// The full names of every interface the view implements (its interface
        /// closure) — used to decide whether a list use is a live-view-satisfiable
        /// interface escape (LINQ, an <c>IList&lt;T&gt;</c> sink) or a concrete
        /// <c>List&lt;T&gt;</c> hand-off that needs a diagnostic.
        /// </summary>
        public HashSet<string> ShimInterfaceClosure { get; }
        public MethodReference CreateDictionaryShim { get; }
        public MethodReference CreateAggregateDictionaryShim { get; }
        public MethodReference CreateAssetRefDictionaryShim { get; }
        public MethodReference CreateNodeRefDictionaryShim { get; }
        public MethodReference CreateComponentRefDictionaryShim { get; }
        public MethodReference CreateSerializedReferenceDictionaryValueShim { get; }
        public MethodReference CreateReferenceAggregateDictionaryValueShim { get; }
        public MethodReference WriteWholeDictionaryValue { get; }
        public MethodReference WriteWholeAggregateDictionary { get; }
        public MethodReference WriteWholeDictionaryAssetRefs { get; }
        public MethodReference WriteWholeDictionaryNodeRefs { get; }
        public MethodReference WriteWholeDictionaryComponentRefs { get; }
        public MethodReference WriteWholeSerializedReferenceDictionary { get; }
        public MethodReference WriteWholeReferenceAggregateDictionary { get; }
        public TypeDefinition AcaciaScriptDictionaryDef { get; }
        public TypeDefinition AcaciaScriptDictionaryEnumeratorDef { get; }
        public TypeDefinition AcaciaScriptDictionaryKeyCollectionDef { get; }
        public TypeDefinition AcaciaScriptDictionaryValueCollectionDef { get; }
        public TypeDefinition AcaciaScriptDictionaryKeyEnumeratorDef { get; }
        public TypeDefinition AcaciaScriptDictionaryValueEnumeratorDef { get; }
        public MethodDefinition DictionaryGetEnumerator { get; }
        public MethodDefinition DictionaryKeyGetEnumerator { get; }
        public MethodDefinition DictionaryValueGetEnumerator { get; }
        public HashSet<string> DictionaryShimInterfaceClosure { get; }
        public HashSet<string> DictionaryKeyInterfaceClosure { get; }
        public HashSet<string> DictionaryValueInterfaceClosure { get; }
        public MethodReference CreateHashSetShim { get; }
        public MethodReference CreateAggregateHashSetShim { get; }
        public MethodReference CreateAssetRefHashSetShim { get; }
        public MethodReference CreateNodeRefHashSetShim { get; }
        public MethodReference CreateComponentRefHashSetShim { get; }
        public MethodReference CreateSerializedReferenceHashSetShim { get; }
        public MethodReference CreateReferenceAggregateHashSetShim { get; }
        public MethodReference WriteWholeHashSetValue { get; }
        public MethodReference WriteWholeAggregateHashSet { get; }
        public MethodReference WriteWholeHashSetAssetRefs { get; }
        public MethodReference WriteWholeHashSetNodeRefs { get; }
        public MethodReference WriteWholeHashSetComponentRefs { get; }
        public MethodReference WriteWholeSerializedReferenceHashSet { get; }
        public MethodReference WriteWholeReferenceAggregateHashSet { get; }
        public TypeDefinition AcaciaScriptHashSetDef { get; }
        public TypeDefinition AcaciaScriptHashSetEnumeratorDef { get; }
        public MethodDefinition HashSetGetEnumerator { get; }
        public HashSet<string> HashSetShimInterfaceClosure { get; }

        private static void CollectInterfaceClosure(TypeDefinition type, HashSet<string> closure)
        {
            foreach (InterfaceImplementation implementation in type.Interfaces)
            {
                TypeDefinition? resolved = implementation.InterfaceType.Resolve();
                if (resolved is not null && closure.Add(resolved.FullName))
                {
                    CollectInterfaceClosure(resolved, closure);
                }
            }
        }

        /// <summary>
        /// Resolve a non-static instance method on <c>AcaciaScript</c> by name,
        /// importing it when the engine is a referenced assembly rather than the
        /// module being woven. The reference and blob helpers are the only members
        /// the weaver calls, and each name is unique on the type.
        /// </summary>
        private static MethodReference ResolveScriptMethod(ModuleDefinition module, string name)
        {
            TypeDefinition scriptType = ResolveEngineType(module, AcaciaScriptFullName, out bool local);
            MethodDefinition method = scriptType.Methods.FirstOrDefault(m => m.Name == name && !m.IsStatic)
                ?? throw new WeaverException(
                    $"'{AcaciaScriptFullName}' has no instance method '{name}'; the referenced engine "
                        + "assembly predates the field weaver's reference-field accessors."
                );
            return local ? method : module.ImportReference(method);
        }

        private static MethodReference ResolveScriptStaticMethod(ModuleDefinition module, string name)
        {
            TypeDefinition scriptType = ResolveEngineType(module, AcaciaScriptFullName, out bool local);
            MethodDefinition method = scriptType.Methods.FirstOrDefault(candidate =>
                candidate.Name == name && candidate.IsStatic
            )
                ?? throw new WeaverException(
                    $"'{AcaciaScriptFullName}' has no static method '{name}'; the referenced engine "
                        + "assembly is missing the aggregate weaving API."
                );
            return local ? method : module.ImportReference(method);
        }

        private static MethodReference ImportNestedMethod(ModuleDefinition module, TypeDefinition type, string name)
        {
            MethodDefinition method = type.Methods.FirstOrDefault(candidate => candidate.Name == name)
                ?? throw new WeaverException(
                    $"'{type.FullName}' has no method '{name}'; the referenced engine assembly "
                        + "is missing the aggregate weaving API."
                );
            return type.Module == module ? method : module.ImportReference(method);
        }

        private static MethodReference ResolveWovenFieldsAttributeCtor(ModuleDefinition module)
        {
            TypeDefinition attributeType = ResolveEngineType(module, WovenFieldsAttributeFullName, out bool local);
            MethodDefinition ctor = attributeType.Methods.FirstOrDefault(m =>
                m.IsConstructor
                && !m.IsStatic
                && m.Parameters.Count == 3
                && m.Parameters[0].ParameterType.MetadataType == MetadataType.UInt64
                && m.Parameters[1].ParameterType.MetadataType == MetadataType.UInt64
                && m.Parameters[2].ParameterType.MetadataType == MetadataType.String
            )
                ?? throw new WeaverException(
                    $"'{WovenFieldsAttributeFullName}' has no type-layout-and-fields constructor; the referenced "
                        + "engine assembly predates the field weaver."
                );
            return local ? ctor : module.ImportReference(ctor);
        }

        // The engine defines these types. When the engine weaves itself the types
        // live in the module being rewritten (no self-reference to resolve);
        // otherwise they come from the referenced engine implementation assembly.
        internal static TypeDefinition ResolveEngineType(ModuleDefinition module, string fullName, out bool local)
        {
            TypeDefinition? inModule = module.GetType(fullName);
            if (inModule is not null)
            {
                local = true;
                return inModule;
            }

            local = false;
            AssemblyNameReference engineReference = module.AssemblyReferences.FirstOrDefault(reference =>
                reference.Name == EngineAssemblyName
            )
                ?? throw new WeaverException(
                    $"target assembly '{module.Assembly.Name.Name}' neither defines nor references "
                        + $"'{fullName}' (no '{EngineAssemblyName}' reference); the field weaver cannot locate "
                        + "the engine type it rewrites against."
                );

            AssemblyDefinition engineAssembly;
            try
            {
                engineAssembly = module.AssemblyResolver.Resolve(engineReference);
            }
            catch (AssemblyResolutionException ex)
            {
                throw new WeaverException(
                    $"could not resolve '{EngineAssemblyName}' from the supplied reference paths; the field "
                        + "weaver needs the engine implementation assembly to import the blob accessor.",
                    ex
                );
            }

            return engineAssembly.MainModule.GetType(fullName)
                ?? throw new WeaverException(
                    $"'{EngineAssemblyName}' does not define '{fullName}'; the referenced engine assembly "
                        + "predates the field weaver."
                );
        }
    }
}
