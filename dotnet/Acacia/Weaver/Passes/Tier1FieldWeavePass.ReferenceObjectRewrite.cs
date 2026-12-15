using Mono.Cecil;
using Mono.Cecil.Cil;
using Acacia.Weaver.ShippedMetadata;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void EmitExactRuntimeTypeTest(
        ModuleDefinition module,
        ILProcessor il,
        TypeReference closedType,
        Instruction mismatch)
    {
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Callvirt, module.ImportReference(
            typeof(object).GetMethod(nameof(object.GetType), Type.EmptyTypes)!));
        il.Emit(OpCodes.Ldtoken, closedType);
        il.Emit(OpCodes.Call, module.ImportReference(
            typeof(Type).GetMethod(
                nameof(Type.GetTypeFromHandle),
                new[] { typeof(RuntimeTypeHandle) })!));
        il.Emit(OpCodes.Ceq);
        il.Emit(OpCodes.Brfalse, mismatch);
    }

    private static void EmitUnsupportedWovenLayout(
        ModuleDefinition module,
        ILProcessor il,
        TypeDefinition owner,
        string layoutKind)
    {
        il.Emit(OpCodes.Ldstr,
            $"runtime type has no woven closed {layoutKind} layout for '{owner.FullName}'.");
        il.Emit(OpCodes.Newobj, module.ImportReference(
            typeof(InvalidOperationException).GetConstructor(new[] { typeof(string) })!));
        il.Emit(OpCodes.Throw);
    }

    private static void RewriteReferenceScratchFieldAccess(
        IReadOnlyList<MethodDefinition> methods,
        IReadOnlyDictionary<FieldDefinition, WovenField> plan,
        IReadOnlyList<ScalarAddressRewrite> addressRewrites)
    {
        var rewritesByMethod = addressRewrites
            .GroupBy(rewrite => rewrite.Method)
            .ToDictionary(group => group.Key, group => group.ToList());
        foreach (MethodDefinition method in methods)
        {
            if (rewritesByMethod.TryGetValue(method, out List<ScalarAddressRewrite>? rewrites))
            {
                foreach (ScalarAddressRewrite rewrite in rewrites)
                {
                    ApplyScalarAddressRewrite(rewrite);
                }
            }

            if (method.IsConstructor && !method.IsStatic)
            {
                continue;
            }
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.Operand is not FieldReference reference)
                {
                    continue;
                }
                FieldDefinition? definition = reference.Resolve();
                if (definition is null || !plan.TryGetValue(definition, out WovenField? woven))
                {
                    continue;
                }
                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    instruction.OpCode = OpCodes.Call;
                    instruction.Operand = CloseReferenceAccessorForField(
                        method.Module,
                        woven.Getter,
                        reference);
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    instruction.OpCode = OpCodes.Call;
                    instruction.Operand = CloseReferenceAccessorForField(
                        method.Module,
                        woven.Setter,
                        reference);
                }
            }
        }
    }

    private static MethodReference CloseReferenceAccessorForField(
        ModuleDefinition module,
        MethodDefinition accessor,
        FieldReference fieldReference)
    {
        if (!accessor.DeclaringType.HasGenericParameters ||
            fieldReference.DeclaringType is not GenericInstanceType context)
        {
            return accessor;
        }
        var closed = new MethodReference(
            accessor.Name,
            module.ImportReference(InflateTypeReference(accessor.ReturnType, context)),
            module.ImportReference(fieldReference.DeclaringType))
        {
            HasThis = accessor.HasThis,
            ExplicitThis = accessor.ExplicitThis,
            CallingConvention = accessor.CallingConvention,
        };
        foreach (ParameterDefinition parameter in accessor.Parameters)
        {
            closed.Parameters.Add(new ParameterDefinition(
                parameter.Name,
                parameter.Attributes,
                module.ImportReference(InflateTypeReference(parameter.ParameterType, context))));
        }
        return closed;
    }

    private static MethodDefinition CreateAttachmentMutationMethod(
        ModuleDefinition module,
        TypeDefinition type,
        FieldDefinition attachmentField,
        string name,
        MethodReference mutation,
        MethodAttributes attributes)
    {
        var method = new MethodDefinition(name, attributes, module.TypeSystem.Void);
        foreach (string parameterName in new[]
                 {
                     "entityBits",
                     "tableOwnerId",
                     "referenceId",
                     "typeId",
                     "layoutId",
                 })
        {
            method.Parameters.Add(new ParameterDefinition(
                parameterName,
                ParameterAttributes.None,
                module.TypeSystem.UInt64));
        }

        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldflda, attachmentField);
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Ldarg_2);
        il.Emit(OpCodes.Ldarg_3);
        il.Emit(OpCodes.Ldarg, method.Parameters[3]);
        il.Emit(OpCodes.Ldarg, method.Parameters[4]);
        il.Emit(OpCodes.Call, mutation);
        il.Emit(OpCodes.Stfld, attachmentField);
        il.Emit(OpCodes.Ret);
        type.Methods.Add(method);
        return method;
    }

    private sealed class ReferenceObjectWeavePlan
    {
        internal ReferenceObjectWeavePlan(
            TypeDefinition type,
            TypeReference closedType,
            CanonicalTypeMetadata manifest,
            IReadOnlyList<ReferenceScratchFieldPlan> fields,
            IReadOnlyList<ReferenceDynamicStringFieldPlan> dynamicStrings,
            IReadOnlyList<ReferenceArrayFieldPlan> arrays,
            IReadOnlyList<ReferenceListFieldPlan> lists,
            IReadOnlyList<ReferenceDictionaryFieldPlan> dictionaries,
            IReadOnlyList<ReferenceSetFieldPlan> sets,
            IReadOnlyList<WovenAggregateField> aggregates)
        {
            Type = type;
            ClosedType = closedType;
            Manifest = manifest;
            Fields = fields;
            DynamicStrings = dynamicStrings;
            Arrays = arrays;
            Lists = lists;
            Dictionaries = dictionaries;
            Sets = sets;
            Aggregates = aggregates;
        }

        internal TypeDefinition Type { get; }
        internal TypeReference ClosedType { get; }
        internal CanonicalTypeMetadata Manifest { get; }
        internal IReadOnlyList<ReferenceScratchFieldPlan> Fields { get; }
        internal IReadOnlyList<ReferenceDynamicStringFieldPlan> DynamicStrings { get; }
        internal IReadOnlyList<ReferenceArrayFieldPlan> Arrays { get; }
        internal IReadOnlyList<ReferenceListFieldPlan> Lists { get; }
        internal IReadOnlyList<ReferenceDictionaryFieldPlan> Dictionaries { get; }
        internal IReadOnlyList<ReferenceSetFieldPlan> Sets { get; }
        internal IReadOnlyList<WovenAggregateField> Aggregates { get; }
        internal FieldDefinition AttachmentField { get; set; } = null!;
        internal MethodDefinition CapturePayload { get; set; } = null!;
        internal MethodDefinition ClearScratch { get; set; } = null!;

        internal IEnumerable<FieldDefinition> CollectionScratchFields()
        {
            foreach (ReferenceDynamicStringFieldPlan field in DynamicStrings)
            {
                yield return field.Woven.Field;
            }
            foreach (ReferenceArrayFieldPlan field in Arrays)
            {
                yield return field.Woven.Field;
            }
            foreach (ReferenceListFieldPlan field in Lists)
            {
                yield return field.Woven.Field;
            }
            foreach (ReferenceDictionaryFieldPlan field in Dictionaries)
            {
                yield return field.Woven.Field;
            }
            foreach (ReferenceSetFieldPlan field in Sets)
            {
                yield return field.Woven.Field;
            }
            foreach (WovenAggregateField aggregate in Aggregates)
            {
                yield return aggregate.Field;
            }
        }

        internal IEnumerable<FieldDefinition> CollectionCacheFields()
        {
            foreach (ReferenceListFieldPlan field in Lists)
            {
                yield return field.Woven.ShimCache;
            }
            foreach (ReferenceDictionaryFieldPlan field in Dictionaries)
            {
                yield return field.Woven.ShimCache;
            }
            foreach (ReferenceSetFieldPlan field in Sets)
            {
                yield return field.Woven.ShimCache;
            }
        }
    }

    private sealed class ReferenceScratchFieldPlan
    {
        internal ReferenceScratchFieldPlan(
            WovenField woven,
            TypeReference effectiveFieldType)
        {
            Woven = woven;
            EffectiveFieldType = effectiveFieldType;
        }

        internal WovenField Woven { get; }
        internal TypeReference EffectiveFieldType { get; }
    }

    private sealed class ReferenceArrayFieldPlan
    {
        internal ReferenceArrayFieldPlan(CanonicalDynamicField manifest, WovenArrayField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal CanonicalDynamicField Manifest { get; }
        internal WovenArrayField Woven { get; }
        internal MethodDefinition ValueEncoder { get; set; } = null!;
    }

    private sealed class ReferenceDynamicStringFieldPlan
    {
        internal ReferenceDynamicStringFieldPlan(
            CanonicalDynamicField manifest,
            WovenField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal CanonicalDynamicField Manifest { get; }
        internal WovenField Woven { get; }
    }

    private sealed class ReferenceListFieldPlan
    {
        internal ReferenceListFieldPlan(CanonicalDynamicField manifest, WovenListField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal CanonicalDynamicField Manifest { get; }
        internal WovenListField Woven { get; }
        internal MethodDefinition ValueEncoder { get; set; } = null!;
    }

    private sealed class ReferenceDictionaryFieldPlan
    {
        internal ReferenceDictionaryFieldPlan(
            CanonicalDynamicField manifest,
            WovenDictionaryField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal CanonicalDynamicField Manifest { get; }
        internal WovenDictionaryField Woven { get; }
        internal MethodDefinition KeyValueEncoder { get; set; } = null!;
        internal MethodDefinition ValueEncoder { get; set; } = null!;
    }

    private sealed class ReferenceSetFieldPlan
    {
        internal ReferenceSetFieldPlan(CanonicalDynamicField manifest, WovenSetField woven)
        {
            Manifest = manifest;
            Woven = woven;
        }

        internal CanonicalDynamicField Manifest { get; }
        internal WovenSetField Woven { get; }
        internal MethodDefinition ValueEncoder { get; set; } = null!;
    }
}
