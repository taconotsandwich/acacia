using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void CreateAggregateScalarLeafMethods(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        WovenField scalar,
        AggregateRootLeaf leaf
    )
    {
        string safeName = SafeGeneratedIdentifier(leaf.StorageName);
        if (scalar.Kind == FieldWeaveKind.StringDynamic)
        {
            var cache = new FieldDefinition(
                $"<{safeName}>k__AggregateStringCache",
                FieldAttributes.Private,
                api.ScriptStringFieldCache
            );
            owner.Fields.Add(cache);
            scalar.CacheField = cache;
        }

        var getter = new MethodDefinition(
            $"<{safeName}>k__AggregateLeafGet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType)
        );
        EmitGetterBody(module, api, getter, scalar);
        owner.Methods.Add(getter);
        scalar.Getter = getter;
        leaf.Getter = getter;

        var setter = new MethodDefinition(
            $"<{safeName}>k__AggregateLeafSet",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.TypeSystem.Void
        );
        setter.Parameters.Add(
            new ParameterDefinition("value", ParameterAttributes.None, module.ImportReference(leaf.ValueType))
        );
        EmitSetterBody(module, api, setter, scalar);
        owner.Methods.Add(setter);
        scalar.Setter = setter;
        leaf.Setter = setter;
        leaf.Scalar = scalar;
    }

    private static void CreateAggregateArrayLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf,
        CanonicalDynamicField manifest
    )
    {
        if (leaf.ValueType is not ArrayType array || array.Rank != 1)
        {
            throw new WeaverException(
                $"aggregate dynamic array leaf '{leaf.StorageName}' has compiled type "
                    + $"'{leaf.ValueType.FullName}', not a single-dimension array."
            );
        }
        TypeReference elementType = module.ImportReference(array.ElementType);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module,
            synthetic,
            "element",
            manifest.ElementTag,
            elementType,
            manifest.ElementLayout
        );
        ValidateScalarCollectionType(synthetic, "array", "element", manifest.ElementTag, elementType);
        (ElementMarshalKind kind, TypeReference refType) = ClassifyElement(
            manifest.ElementTag,
            elementType,
            synthetic,
            manifest.ReferenceContract
        );
        var field = new WovenArrayField(
            owner,
            synthetic,
            manifest.ElementTag,
            elementType,
            kind,
            module.ImportReference(refType),
            manifest.HasInitializer
        )
        {
            AggregateCodec = codec,
            FieldId = leaf.FieldId,
        };
        CreateArrayForwarders(module, api, field);
        leaf.Array = field;
        leaf.Setter = field.SetAll;
        leaf.Getter = CreateAggregateArraySnapshotGetter(module, api, owner, leaf, field);
    }

    private static void CreateAggregateListLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf,
        CanonicalDynamicField manifest
    )
    {
        if (
            leaf.ValueType is not GenericInstanceType list
            || list.ElementType.FullName != ListOpenTypeFullName
            || list.GenericArguments.Count != 1
        )
        {
            throw new WeaverException(
                $"aggregate dynamic list leaf '{leaf.StorageName}' has compiled type "
                    + $"'{leaf.ValueType.FullName}', not List<T>."
            );
        }
        TypeReference elementType = module.ImportReference(list.GenericArguments[0]);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module,
            synthetic,
            "element",
            manifest.ElementTag,
            elementType,
            manifest.ElementLayout
        );
        ValidateScalarCollectionType(synthetic, "list", "element", manifest.ElementTag, elementType);
        (ElementMarshalKind kind, TypeReference _) = ClassifyElement(
            manifest.ElementTag,
            elementType,
            synthetic,
            manifest.ReferenceContract
        );
        var field = new WovenListField(
            owner,
            synthetic,
            manifest.ElementTag,
            elementType,
            kind,
            manifest.HasInitializer
        )
        {
            AggregateCodec = codec,
            FieldId = leaf.FieldId,
        };
        CreateListForwarders(module, api, field);
        leaf.List = field;
        leaf.Setter = field.SetAll;
        leaf.Getter = CreateAggregateCollectionSnapshotGetter(
            module,
            api,
            owner,
            leaf,
            field.ShimGetter,
            ScriptFieldTagContract.DynamicListKind
        );
    }

    private static void CreateAggregateDictionaryLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf,
        CanonicalDynamicField manifest
    )
    {
        if (
            leaf.ValueType is not GenericInstanceType dictionary
            || dictionary.ElementType.FullName != DictionaryOpenTypeFullName
            || dictionary.GenericArguments.Count != 2
        )
        {
            throw new WeaverException(
                $"aggregate dynamic dictionary leaf '{leaf.StorageName}' has compiled type "
                    + $"'{leaf.ValueType.FullName}', not Dictionary<TKey,TValue>."
            );
        }
        TypeReference keyType = module.ImportReference(dictionary.GenericArguments[0]);
        TypeReference valueType = module.ImportReference(dictionary.GenericArguments[1]);
        AggregateRoleCodec? keyCodec = ValidateAggregateRole(
            module,
            synthetic,
            "key",
            manifest.KeyTag,
            keyType,
            manifest.KeyLayout
        );
        AggregateRoleCodec? valueCodec = ValidateAggregateRole(
            module,
            synthetic,
            "value",
            manifest.ValueTag,
            valueType,
            manifest.ValueLayout
        );
        if (manifest.KeyTag != ScriptFieldTagContract.Aggregate && ScalarTagForType(keyType) != manifest.KeyTag)
        {
            throw new WeaverException($"aggregate dictionary leaf '{leaf.StorageName}' key tag/type skew.");
        }
        ValidateScalarCollectionType(synthetic, "dictionary", "value", manifest.ValueTag, valueType);
        (ElementMarshalKind keyKind, TypeReference _) = ClassifyElement(manifest.KeyTag, keyType, synthetic);
        (ElementMarshalKind valueKind, TypeReference _) = ClassifyElement(
            manifest.ValueTag,
            valueType,
            synthetic,
            manifest.ReferenceContract
        );
        var field = new WovenDictionaryField(
            owner,
            synthetic,
            manifest.KeyTag,
            manifest.ValueTag,
            keyType,
            valueType,
            keyKind,
            valueKind,
            manifest.HasInitializer
        )
        {
            KeyAggregateCodec = keyCodec,
            ValueAggregateCodec = valueCodec,
            FieldId = leaf.FieldId,
        };
        CreateDictionaryForwarders(module, api, field);
        leaf.Dictionary = field;
        leaf.Setter = field.SetAll;
        leaf.Getter = CreateAggregateCollectionSnapshotGetter(
            module,
            api,
            owner,
            leaf,
            field.ShimGetter,
            ScriptFieldTagContract.DynamicDictionaryKind
        );
    }

    private static void CreateAggregateSetLeafForwarders(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        FieldDefinition synthetic,
        AggregateRootLeaf leaf,
        CanonicalDynamicField manifest
    )
    {
        if (
            leaf.ValueType is not GenericInstanceType set
            || set.ElementType.FullName != HashSetOpenTypeFullName
            || set.GenericArguments.Count != 1
        )
        {
            throw new WeaverException(
                $"aggregate dynamic set leaf '{leaf.StorageName}' has compiled type "
                    + $"'{leaf.ValueType.FullName}', not HashSet<T>."
            );
        }
        TypeReference elementType = module.ImportReference(set.GenericArguments[0]);
        AggregateRoleCodec? codec = ValidateAggregateRole(
            module,
            synthetic,
            "element",
            manifest.ElementTag,
            elementType,
            manifest.ElementLayout
        );
        ValidateScalarCollectionType(synthetic, "set", "element", manifest.ElementTag, elementType);
        (ElementMarshalKind kind, TypeReference _) = ClassifyElement(
            manifest.ElementTag,
            elementType,
            synthetic,
            manifest.ReferenceContract
        );
        var field = new WovenSetField(owner, synthetic, manifest.ElementTag, elementType, kind, manifest.HasInitializer)
        {
            AggregateCodec = codec,
            FieldId = leaf.FieldId,
        };
        CreateSetForwarders(module, api, field);
        leaf.Set = field;
        leaf.Setter = field.SetAll;
        leaf.Getter = CreateAggregateCollectionSnapshotGetter(
            module,
            api,
            owner,
            leaf,
            field.ShimGetter,
            ScriptFieldTagContract.DynamicSetKind
        );
    }

    private static MethodDefinition CreateAggregateArraySnapshotGetter(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        AggregateRootLeaf leaf,
        WovenArrayField field
    )
    {
        string safeName = SafeGeneratedIdentifier(leaf.StorageName);
        var getter = new MethodDefinition(
            $"<{safeName}>k__AggregateArraySnapshot",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType)
        );
        getter.Body.InitLocals = true;
        var length = new VariableDefinition(module.TypeSystem.Int32);
        var index = new VariableDefinition(module.TypeSystem.Int32);
        var result = new VariableDefinition(module.ImportReference(leaf.ValueType));
        getter.Body.Variables.Add(length);
        getter.Body.Variables.Add(index);
        getter.Body.Variables.Add(result);

        ILProcessor il = getter.Body.GetILProcessor();
        var nonNull = Instruction.Create(OpCodes.Nop);
        var loopCheck = Instruction.Create(OpCodes.Nop);
        var loopBody = Instruction.Create(OpCodes.Nop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);
        il.Emit(OpCodes.Call, api.IsDynamicCollectionNull);
        il.Emit(OpCodes.Brfalse, nonNull);
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ret);
        il.Append(nonNull);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, field.Length);
        il.Emit(OpCodes.Stloc, length);
        il.Emit(OpCodes.Ldloc, length);
        il.Emit(OpCodes.Newarr, field.ElementType);
        il.Emit(OpCodes.Stloc, result);
        il.Emit(OpCodes.Ldc_I4_0);
        il.Emit(OpCodes.Stloc, index);
        il.Emit(OpCodes.Br, loopCheck);
        il.Append(loopBody);
        il.Emit(OpCodes.Ldloc, result);
        il.Emit(OpCodes.Ldloc, index);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldloc, index);
        il.Emit(OpCodes.Call, field.Getter);
        il.Emit(OpCodes.Stelem_Any, field.ElementType);
        il.Emit(OpCodes.Ldloc, index);
        il.Emit(OpCodes.Ldc_I4_1);
        il.Emit(OpCodes.Add);
        il.Emit(OpCodes.Stloc, index);
        il.Append(loopCheck);
        il.Emit(OpCodes.Ldloc, index);
        il.Emit(OpCodes.Ldloc, length);
        il.Emit(OpCodes.Blt, loopBody);
        il.Emit(OpCodes.Ldloc, result);
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }

    private static MethodDefinition CreateAggregateCollectionSnapshotGetter(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        AggregateRootLeaf leaf,
        MethodDefinition shimGetter,
        int kind
    )
    {
        string safeName = SafeGeneratedIdentifier(leaf.StorageName);
        var getter = new MethodDefinition(
            $"<{safeName}>k__AggregateCollectionSnapshot",
            MethodAttributes.Private | MethodAttributes.HideBySig,
            module.ImportReference(leaf.ValueType)
        );
        ILProcessor il = getter.Body.GetILProcessor();
        var nonNull = Instruction.Create(OpCodes.Nop);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)leaf.FieldId));
        il.Emit(OpCodes.Ldstr, leaf.StorageName);
        il.Emit(OpCodes.Call, api.IsDynamicCollectionNull);
        il.Emit(OpCodes.Brfalse, nonNull);
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ret);
        il.Append(nonNull);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, shimGetter);

        MethodReference constructor = AggregateCollectionCopyConstructor(
            module,
            leaf.ValueType,
            kind,
            leaf.StorageName
        );
        il.Emit(OpCodes.Newobj, constructor);
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(getter);
        return getter;
    }

    private static MethodReference AggregateCollectionCopyConstructor(
        ModuleDefinition module,
        TypeReference closedType,
        int kind,
        string site
    )
    {
        string parameterOpenType = kind switch
        {
            ScriptFieldTagContract.DynamicListKind or ScriptFieldTagContract.DynamicSetKind =>
                "System.Collections.Generic.IEnumerable`1",
            ScriptFieldTagContract.DynamicDictionaryKind => "System.Collections.Generic.IDictionary`2",
            _ => throw new WeaverException($"unsupported aggregate collection snapshot kind {kind} for '{site}'."),
        };
        TypeDefinition definition = SafeResolve(closedType)
            ?? throw new WeaverException(
                $"cannot resolve aggregate collection type '{closedType.FullName}' for '{site}'."
            );
        MethodDefinition? constructor = definition.Methods.FirstOrDefault(method =>
            method.IsConstructor
            && !method.IsStatic
            && method.Parameters.Count == 1
            && method.Parameters[0].ParameterType is GenericInstanceType parameter
            && parameter.ElementType.FullName == parameterOpenType
        );
        if (constructor is null)
        {
            throw new WeaverException(
                $"aggregate collection type '{closedType.FullName}' has no canonical copy "
                    + $"constructor accepting '{parameterOpenType}' for '{site}'."
            );
        }
        return CloseAggregateHostMethod(module, constructor, closedType);
    }

    private static MethodReference CloseAggregateHostMethod(
        ModuleDefinition module,
        MethodDefinition method,
        TypeReference closedOwner
    )
    {
        MethodReference imported = module.ImportReference(method);
        var reference = new MethodReference(imported.Name, imported.ReturnType, module.ImportReference(closedOwner))
        {
            HasThis = imported.HasThis,
            ExplicitThis = imported.ExplicitThis,
            CallingConvention = imported.CallingConvention,
        };
        foreach (ParameterDefinition parameter in imported.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }
        return reference;
    }

    private static void EmitAggregateRootGetter(
        ModuleDefinition module,
        MethodDefinition getter,
        WovenAggregateField woven
    )
    {
        getter.Body.InitLocals = true;
        var root = new VariableDefinition(module.ImportReference(woven.Field.FieldType));
        getter.Body.Variables.Add(root);
        var nodeLocals = CreateAggregateNodeLocals(module, getter, woven.Nodes);
        ILProcessor il = getter.Body.GetILProcessor();

        EmitInitializeAggregateLocal(module, il, root, woven.Field.FieldType);
        foreach (AggregateNode node in woven.Nodes)
        {
            EmitInitializeAggregateLocal(module, il, nodeLocals[node.Key], node.ValueType);
        }

        foreach (AggregateRootLeaf leaf in woven.Leaves)
        {
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            VariableDefinition parent = AggregateLeafParentLocal(root, nodeLocals, leaf.Segments);
            EmitLoadAggregateReceiver(il, parent, terminal.OwnerType);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, leaf.Getter);
            il.Emit(OpCodes.Call, CloseAggregateAccessor(module, terminal.Accessors.Setter, terminal.OwnerType));
        }

        AssembleAggregateNodes(module, il, root, nodeLocals, woven.Nodes);
        il.Emit(OpCodes.Ldloc, root);
        il.Emit(OpCodes.Ret);
    }
}
