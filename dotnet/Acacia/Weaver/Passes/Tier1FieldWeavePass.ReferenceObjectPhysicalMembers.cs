using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void CreateReferencePhysicalMembers(
        ModuleDefinition module,
        WeaveApi api,
        IReadOnlyList<ReferenceObjectWeavePlan> plans,
        MethodReference isDetached,
        MethodReference readFixedValue,
        MethodReference writeFixedValue,
        MethodReference readFixedBoxed,
        MethodReference writeFixedBoxed,
        MethodReference readReference,
        MethodReference writeReference,
        MethodReference readDynamicString,
        MethodReference writeDynamicString,
        MethodReference readArrayLength,
        MethodReference readArrayElement,
        MethodReference writeArrayElement,
        MethodReference writeWholeArray,
        MethodReference readReferenceAggregateArrayLength,
        MethodReference readReferenceAggregateArrayElement,
        MethodReference writeReferenceAggregateArrayElement,
        MethodReference writeWholeReferenceAggregateArray,
        MethodReference createListView,
        MethodReference createReferenceAggregateListView,
        MethodReference createDictionaryView,
        MethodReference createReferenceAggregateDictionaryValueView,
        MethodReference createSetView,
        MethodReference createReferenceAggregateSetView,
        MethodReference writeListView,
        MethodReference writeDictionaryView,
        MethodReference writeSetView,
        TypeDefinition runtimeDefinition,
        MethodReference beginAggregateWrite,
        MethodReference commitAggregateWrite,
        TypeReference writerType,
        MethodReference writePayloadFixedValue,
        MethodReference writeFixedReference,
        MethodReference writePayloadDynamicString,
        MethodReference writeDynamicArray,
        MethodReference writeDynamicList,
        MethodReference writeDynamicDictionary,
        MethodReference writeDynamicSet,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue
    )
    {
        foreach (
            IGrouping<FieldDefinition, (ReferenceObjectWeavePlan Plan, ReferenceScratchFieldPlan Field)> group in plans
                .SelectMany(plan => plan.Fields.Select(field => (plan, field)))
                .GroupBy(item => item.field.Woven.Field)
        )
        {
            CreateReferenceScratchPropertyVariants(
                module,
                group.Select(item => (item.Plan, item.Field)).ToList(),
                isDetached,
                readFixedValue,
                writeFixedValue,
                readFixedBoxed,
                writeFixedBoxed,
                readReference,
                writeReference
            );
        }

        foreach (
            IGrouping<
                FieldDefinition,
                (ReferenceObjectWeavePlan Plan, ReferenceDynamicStringFieldPlan Field)
            > group in plans
                .SelectMany(plan => plan.DynamicStrings.Select(field => (plan, field)))
                .GroupBy(item => item.field.Woven.Field)
        )
        {
            (ReferenceObjectWeavePlan Plan, ReferenceDynamicStringFieldPlan Field) first = group.First();
            CreateReferenceDynamicStringProperty(
                module,
                first.Plan,
                first.Field,
                isDetached,
                readDynamicString,
                writeDynamicString
            );
            foreach ((ReferenceObjectWeavePlan _, ReferenceDynamicStringFieldPlan duplicate) in group.Skip(1))
            {
                duplicate.Woven.Getter = first.Field.Woven.Getter;
                duplicate.Woven.Setter = first.Field.Woven.Setter;
            }
        }

        var runtime = new ReferenceAggregateRuntimeApi(module, runtimeDefinition);
        var arrays = new Dictionary<FieldDefinition, ReferenceArrayFieldPlan>();
        var lists = new Dictionary<FieldDefinition, ReferenceListFieldPlan>();
        var dictionaries = new Dictionary<FieldDefinition, ReferenceDictionaryFieldPlan>();
        var sets = new Dictionary<FieldDefinition, ReferenceSetFieldPlan>();
        var aggregates = new HashSet<FieldDefinition>();
        foreach (ReferenceObjectWeavePlan plan in plans)
        {
            var newArrays = new List<ReferenceArrayFieldPlan>();
            foreach (ReferenceArrayFieldPlan field in plan.Arrays)
            {
                if (arrays.TryGetValue(field.Woven.Field, out ReferenceArrayFieldPlan? canonical))
                {
                    CopyReferenceArrayPlan(canonical, field);
                }
                else
                {
                    arrays.Add(field.Woven.Field, field);
                    newArrays.Add(field);
                }
            }
            var newLists = new List<ReferenceListFieldPlan>();
            foreach (ReferenceListFieldPlan field in plan.Lists)
            {
                if (lists.TryGetValue(field.Woven.Field, out ReferenceListFieldPlan? canonical))
                    CopyReferenceListPlan(canonical, field);
                else
                {
                    lists.Add(field.Woven.Field, field);
                    newLists.Add(field);
                }
            }
            var newDictionaries = new List<ReferenceDictionaryFieldPlan>();
            foreach (ReferenceDictionaryFieldPlan field in plan.Dictionaries)
            {
                if (dictionaries.TryGetValue(field.Woven.Field, out ReferenceDictionaryFieldPlan? canonical))
                {
                    CopyReferenceDictionaryPlan(canonical, field);
                }
                else
                {
                    dictionaries.Add(field.Woven.Field, field);
                    newDictionaries.Add(field);
                }
            }
            var newSets = new List<ReferenceSetFieldPlan>();
            foreach (ReferenceSetFieldPlan field in plan.Sets)
            {
                if (sets.TryGetValue(field.Woven.Field, out ReferenceSetFieldPlan? canonical))
                    CopyReferenceSetPlan(canonical, field);
                else
                {
                    sets.Add(field.Woven.Field, field);
                    newSets.Add(field);
                }
            }
            List<WovenAggregateField> newAggregates = plan
                .Aggregates.Where(aggregate => aggregates.Add(aggregate.Field))
                .ToList();
            var physical = new ReferenceObjectWeavePlan(
                plan.Type,
                plan.ClosedType,
                plan.Manifest,
                Array.Empty<ReferenceScratchFieldPlan>(),
                Array.Empty<ReferenceDynamicStringFieldPlan>(),
                newArrays,
                newLists,
                newDictionaries,
                newSets,
                Array.Empty<WovenAggregateField>()
            )
            {
                AttachmentField = plan.AttachmentField,
            };
            CreateReferenceCollectionForwarders(
                module,
                api,
                physical,
                isDetached,
                readArrayLength,
                readArrayElement,
                writeArrayElement,
                writeWholeArray,
                readReferenceAggregateArrayLength,
                readReferenceAggregateArrayElement,
                writeReferenceAggregateArrayElement,
                writeWholeReferenceAggregateArray,
                createListView,
                createReferenceAggregateListView,
                createDictionaryView,
                createReferenceAggregateDictionaryValueView,
                createSetView,
                createReferenceAggregateSetView,
                writeListView,
                writeDictionaryView,
                writeSetView,
                runtime,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue
            );
            foreach (WovenAggregateField aggregate in newAggregates)
            {
                var aggregatePhysical = new ReferenceObjectWeavePlan(
                    aggregate.DeclaringType,
                    aggregate.DeclaringType,
                    plan.Manifest,
                    Array.Empty<ReferenceScratchFieldPlan>(),
                    Array.Empty<ReferenceDynamicStringFieldPlan>(),
                    Array.Empty<ReferenceArrayFieldPlan>(),
                    Array.Empty<ReferenceListFieldPlan>(),
                    Array.Empty<ReferenceDictionaryFieldPlan>(),
                    Array.Empty<ReferenceSetFieldPlan>(),
                    new[] { aggregate }
                )
                {
                    AttachmentField = plan.AttachmentField,
                };
                CreateReferenceAggregateFields(
                    module,
                    api,
                    aggregatePhysical,
                    isDetached,
                    runtimeDefinition,
                    beginAggregateWrite,
                    commitAggregateWrite,
                    writerType,
                    writePayloadFixedValue,
                    writeFixedReference,
                    writePayloadDynamicString,
                    writeDynamicArray,
                    writeDynamicList,
                    writeDynamicDictionary,
                    writeDynamicSet,
                    valueWriterType,
                    valueWriterWriteCollectionValue,
                    valueWriterWriteReferenceAggregateCollectionValue
                );
            }
        }
    }

    private static void CopyReferenceArrayPlan(ReferenceArrayFieldPlan source, ReferenceArrayFieldPlan destination)
    {
        destination.Woven.Getter = source.Woven.Getter;
        destination.Woven.Setter = source.Woven.Setter;
        destination.Woven.Length = source.Woven.Length;
        destination.Woven.SetAll = source.Woven.SetAll;
        destination.Woven.Snapshot = source.Woven.Snapshot;
        destination.ValueEncoder = source.ValueEncoder;
    }

    private static void CopyReferenceListPlan(ReferenceListFieldPlan source, ReferenceListFieldPlan destination)
    {
        destination.Woven.ShimCache = source.Woven.ShimCache;
        destination.Woven.ShimGetter = source.Woven.ShimGetter;
        destination.Woven.SetAll = source.Woven.SetAll;
        destination.ValueEncoder = source.ValueEncoder;
    }

    private static void CopyReferenceDictionaryPlan(
        ReferenceDictionaryFieldPlan source,
        ReferenceDictionaryFieldPlan destination
    )
    {
        destination.Woven.ShimCache = source.Woven.ShimCache;
        destination.Woven.ShimGetter = source.Woven.ShimGetter;
        destination.Woven.SetAll = source.Woven.SetAll;
        destination.KeyValueEncoder = source.KeyValueEncoder;
        destination.ValueEncoder = source.ValueEncoder;
    }

    private static void CopyReferenceSetPlan(ReferenceSetFieldPlan source, ReferenceSetFieldPlan destination)
    {
        destination.Woven.ShimCache = source.Woven.ShimCache;
        destination.Woven.ShimGetter = source.Woven.ShimGetter;
        destination.Woven.SetAll = source.Woven.SetAll;
        destination.ValueEncoder = source.ValueEncoder;
    }

    private static List<ReferenceAttachmentGroup> BuildReferenceAttachmentGroups(
        IReadOnlyList<ReferenceObjectWeavePlan> plans
    )
    {
        var byOwner = new Dictionary<TypeDefinition, ReferenceAttachmentGroup>();
        foreach (
            ReferenceObjectWeavePlan plan in plans.OrderBy(
                candidate => candidate.Manifest.FullName,
                StringComparer.Ordinal
            )
        )
        {
            TypeDefinition owner = plan.Type;
            while (owner.BaseType is not null)
            {
                TypeDefinition? candidate = SafeResolve(owner.BaseType);
                if (candidate is null || candidate.Module != owner.Module || candidate.FullName == "System.Object")
                {
                    break;
                }
                owner = candidate;
            }
            if (!byOwner.TryGetValue(owner, out ReferenceAttachmentGroup? group))
            {
                group = new ReferenceAttachmentGroup(owner);
                byOwner.Add(owner, group);
            }
            group.Plans.Add(plan);
        }
        return byOwner.Values.OrderBy(group => group.Owner.FullName, StringComparer.Ordinal).ToList();
    }

    private static MethodDefinition CreateReferenceClearHelper(
        ModuleDefinition module,
        ReferenceObjectWeavePlan plan,
        MethodReference clearCollectionScratch
    )
    {
        var method = new MethodDefinition(
            $"<Clear_{plan.Manifest.TypeId:X16}>k__AcaciaReferenceScratch",
            MethodAttributes.Assembly | MethodAttributes.HideBySig,
            module.TypeSystem.Void
        );
        ILProcessor il = method.Body.GetILProcessor();
        foreach (
            FieldDefinition field in plan
                .Fields.Select(item => item.Woven.Field)
                .Concat(plan.CollectionScratchFields())
                .Concat(plan.CollectionCacheFields())
                .Distinct()
        )
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldflda, field);
            il.Emit(OpCodes.Initobj, field.FieldType);
        }
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, clearCollectionScratch);
        il.Emit(OpCodes.Ret);
        plan.Type.Methods.Add(method);
        plan.ClearScratch = method;
        return method;
    }

    private static MethodDefinition CreateReferencePlanDispatcher(
        ModuleDefinition module,
        ReferenceAttachmentGroup group,
        string name,
        TypeReference? parameterType,
        MethodAttributes attributes,
        Func<ReferenceObjectWeavePlan, MethodDefinition> selectTarget
    )
    {
        var method = new MethodDefinition(name, attributes, module.TypeSystem.Void);
        if (parameterType is not null)
        {
            method.Parameters.Add(new ParameterDefinition("writer", ParameterAttributes.None, parameterType));
        }
        MethodReference getType = module.ImportReference(
            typeof(object).GetMethod(nameof(object.GetType), Type.EmptyTypes)!
        );
        MethodReference getTypeFromHandle = module.ImportReference(
            typeof(Type).GetMethod(nameof(Type.GetTypeFromHandle), new[] { typeof(RuntimeTypeHandle) })!
        );
        ILProcessor il = method.Body.GetILProcessor();
        foreach (
            ReferenceObjectWeavePlan plan in group.Plans.OrderBy(
                candidate => candidate.Manifest.FullName,
                StringComparer.Ordinal
            )
        )
        {
            Instruction next = il.Create(OpCodes.Nop);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Callvirt, getType);
            il.Emit(OpCodes.Ldtoken, plan.ClosedType);
            il.Emit(OpCodes.Call, getTypeFromHandle);
            il.Emit(OpCodes.Ceq);
            il.Emit(OpCodes.Brfalse, next);
            MethodDefinition target = selectTarget(plan);
            il.Emit(OpCodes.Ldarg_0);
            if (!ReferenceEquals(target.DeclaringType, group.Owner))
                il.Emit(OpCodes.Castclass, plan.ClosedType);
            if (parameterType is not null)
                il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, CloseReferencePlanMethod(module, target, plan.ClosedType));
            il.Emit(OpCodes.Ret);
            il.Append(next);
        }
        il.Emit(
            OpCodes.Ldstr,
            $"runtime type is not one of the closed reference layouts woven for '{group.Owner.FullName}'."
        );
        il.Emit(
            OpCodes.Newobj,
            module.ImportReference(typeof(InvalidOperationException).GetConstructor(new[] { typeof(string) })!)
        );
        il.Emit(OpCodes.Throw);
        group.Owner.Methods.Add(method);
        return method;
    }

    private static MethodReference CloseReferencePlanMethod(
        ModuleDefinition module,
        MethodDefinition method,
        TypeReference closedDeclaringType
    )
    {
        if (!method.DeclaringType.HasGenericParameters)
            return method;
        if (SafeResolve(closedDeclaringType) != method.DeclaringType)
            return method;
        GenericInstanceType? context = closedDeclaringType as GenericInstanceType;
        var closed = new MethodReference(
            method.Name,
            module.ImportReference(InflateTypeReference(method.ReturnType, context)),
            module.ImportReference(closedDeclaringType)
        )
        {
            HasThis = method.HasThis,
            ExplicitThis = method.ExplicitThis,
            CallingConvention = method.CallingConvention,
        };
        foreach (ParameterDefinition parameter in method.Parameters)
        {
            closed.Parameters.Add(
                new ParameterDefinition(
                    parameter.Name,
                    parameter.Attributes,
                    module.ImportReference(InflateTypeReference(parameter.ParameterType, context))
                )
            );
        }
        return closed;
    }

    private sealed class ReferenceAttachmentGroup
    {
        internal ReferenceAttachmentGroup(TypeDefinition owner)
        {
            Owner = owner;
        }

        internal TypeDefinition Owner { get; }
        internal List<ReferenceObjectWeavePlan> Plans { get; } = new();
        internal FieldDefinition AttachmentField { get; set; } = null!;
    }
}
