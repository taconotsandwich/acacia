using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void CreateListForwarders(ModuleDefinition module, WeaveApi api, WovenListField woven)
    {
        if (woven.AggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.AggregateCodec);
        }
        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        GenericInstanceType shimType = MakeClosedType(module, api.AcaciaScriptListDef, woven.ElementType);

        var cache = new FieldDefinition(
            $"<{field.Name}>k__ListShimCache", FieldAttributes.Private, shimType);
        woven.DeclaringType.Fields.Add(cache);
        woven.ShimCache = cache;

        var getter = new MethodDefinition(
            $"<{field.Name}>k__ListShim",
            visibility | MethodAttributes.HideBySig,
            shimType);
        EmitListShimGetterBody(module, api, getter, woven, cache);
        woven.DeclaringType.Methods.Add(getter);
        woven.ShimGetter = getter;

        var setAll = new MethodDefinition(
            $"<{field.Name}>k__ListSetAll",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setAll.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, field.FieldType));
        EmitListSetAllBody(module, api, setAll, woven);
        woven.DeclaringType.Methods.Add(setAll);
        woven.SetAll = setAll;
    }

    private static void EmitListShimGetterBody(
        ModuleDefinition module, WeaveApi api, MethodDefinition getter, WovenListField woven, FieldDefinition cache)
    {
        // A value/string shim binds through CreateListShim<T>(name, tag, isString); a
        // reference shim binds through the matching ref factory (which bakes the tag
        // and the resolve/extract marshaling), taking only (name):
        //   if (this.<cache> is null) this.<cache> = this.Create*ListShim<T>(name[, tag, isString]);
        //   return this.<cache>;
        bool isRef = woven.ElementKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ElementKind switch
        {
            ElementMarshalKind.Aggregate when
                woven.AggregateCodec!.ContainsSerializedReferences =>
                api.CreateReferenceAggregateListShim,
            ElementMarshalKind.Aggregate => api.CreateAggregateListShim,
            ElementMarshalKind.AssetRef => api.CreateAssetRefListShim,
            ElementMarshalKind.NodeRef => api.CreateNodeRefListShim,
            ElementMarshalKind.ComponentRef => api.CreateComponentRefListShim,
            ElementMarshalKind.SerializedReference => api.CreateSerializedReferenceListShim,
            _ => api.CreateListShim,
        };
        MethodReference create = GenericMethodOver(open, woven.ElementType);

        ILProcessor il = getter.Body.GetILProcessor();
        var reload = Instruction.Create(OpCodes.Ldarg_0);
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Brtrue_S, reload));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));   // stfld target
        il.Append(Instruction.Create(OpCodes.Ldarg_0));   // factory receiver
        il.Append(Instruction.Create(OpCodes.Ldc_I4, checked((int)woven.FieldId)));
        il.Append(Instruction.Create(OpCodes.Ldstr, woven.Field.Name));
        if (woven.ElementKind == ElementMarshalKind.Aggregate)
        {
            if (woven.AggregateCodec!.ContainsSerializedReferences)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    il,
                    woven.AggregateCodec,
                    woven.ElementType);
            }
            else
            {
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Encode,
                    woven.ElementType,
                    new ArrayType(module.TypeSystem.Byte));
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Decode,
                    new ArrayType(module.TypeSystem.Byte),
                    woven.ElementType);
            }
        }
        else if (!isRef)
        {
            il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.ElementTag));
            il.Append(Instruction.Create(OpCodes.Ldc_I4, woven.IsStringElement ? 1 : 0));
        }

        il.Append(Instruction.Create(OpCodes.Call, create));
        il.Append(Instruction.Create(OpCodes.Stfld, cache));
        il.Append(reload);
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Ret));
    }

    private static void EmitListSetAllBody(
        ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenListField woven)
    {
        ILProcessor il = setAll.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.Aggregate:
                il.Emit(OpCodes.Ldarg_1);
                if (woven.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        woven.AggregateCodec,
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteWholeReferenceAggregateList,
                        woven.ElementType));
                }
                else
                {
                    EmitAggregateCodecDelegate(
                        module,
                        il,
                        woven.AggregateCodec.Encode,
                        woven.ElementType,
                        new ArrayType(module.TypeSystem.Byte));
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteWholeAggregateList, woven.ElementType));
                }
                break;
            case ElementMarshalKind.String:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, api.WriteWholeListStrings);
                break;
            case ElementMarshalKind.AssetRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListAssetRefs, woven.ElementType));
                break;
            case ElementMarshalKind.NodeRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListNodeRefs, woven.ElementType));
                break;
            case ElementMarshalKind.ComponentRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListComponentRefs, woven.ElementType));
                break;
            case ElementMarshalKind.SerializedReference:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(
                    api.WriteWholeSerializedReferenceList,
                    woven.ElementType));
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteWholeListValue, woven.ElementType));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    // ------------------------------------------------------------------
    // Dictionary / set shim-getter + set-all synthesis
    // ------------------------------------------------------------------

    private static void CreateDictionaryForwarders(
        ModuleDefinition module, WeaveApi api, WovenDictionaryField woven)
    {
        if (woven.KeyAggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.KeyAggregateCodec);
        }
        if (woven.ValueAggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.ValueAggregateCodec);
        }
        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        GenericInstanceType shimType = MakeClosedType(
            module, api.AcaciaScriptDictionaryDef, woven.KeyType, woven.ValueType);

        var cache = new FieldDefinition(
            $"<{field.Name}>k__DictionaryShimCache", FieldAttributes.Private, shimType);
        woven.DeclaringType.Fields.Add(cache);
        woven.ShimCache = cache;

        var getter = new MethodDefinition(
            $"<{field.Name}>k__DictionaryShim",
            visibility | MethodAttributes.HideBySig,
            shimType);
        EmitDictionaryShimGetterBody(module, api, getter, woven, cache);
        woven.DeclaringType.Methods.Add(getter);
        woven.ShimGetter = getter;

        var setAll = new MethodDefinition(
            $"<{field.Name}>k__DictionarySetAll",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setAll.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, field.FieldType));
        EmitDictionarySetAllBody(module, api, setAll, woven);
        woven.DeclaringType.Methods.Add(setAll);
        woven.SetAll = setAll;
    }

    private static void EmitDictionaryShimGetterBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition getter,
        WovenDictionaryField woven,
        FieldDefinition cache)
    {
        bool isAggregate = woven.KeyKind == ElementMarshalKind.Aggregate ||
                           woven.ValueKind == ElementMarshalKind.Aggregate;
        bool isSerializedReference =
            woven.ValueKind == ElementMarshalKind.SerializedReference;
        bool isReferenceAggregate =
            woven.ValueAggregateCodec?.ContainsSerializedReferences == true;
        bool isReference = woven.ValueKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ValueKind switch
        {
            ElementMarshalKind.AssetRef => api.CreateAssetRefDictionaryShim,
            ElementMarshalKind.NodeRef => api.CreateNodeRefDictionaryShim,
            ElementMarshalKind.ComponentRef => api.CreateComponentRefDictionaryShim,
            ElementMarshalKind.SerializedReference =>
                api.CreateSerializedReferenceDictionaryValueShim,
            _ => api.CreateDictionaryShim,
        };
        if (isAggregate && !isSerializedReference)
        {
            open = isReferenceAggregate
                ? api.CreateReferenceAggregateDictionaryValueShim
                : api.CreateAggregateDictionaryShim;
        }
        MethodReference create = GenericMethodOver(open, woven.KeyType, woven.ValueType);

        ILProcessor il = getter.Body.GetILProcessor();
        var reload = Instruction.Create(OpCodes.Ldarg_0);
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Brtrue_S, reload));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldc_I4, checked((int)woven.FieldId)));
        il.Append(Instruction.Create(OpCodes.Ldstr, woven.Field.Name));
        il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.KeyTag));
        if (isSerializedReference)
        {
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
        }
        else if (isReferenceAggregate)
        {
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                woven.ValueAggregateCodec!,
                woven.ValueType);
        }
        else if (isAggregate)
        {
            il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.ValueTag));
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.ValueAggregateCodec, woven.ValueType);
        }
        else if (!isReference)
        {
            il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.ValueTag));
        }
        il.Append(Instruction.Create(OpCodes.Call, create));
        il.Append(Instruction.Create(OpCodes.Stfld, cache));
        il.Append(reload);
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Ret));
    }

    private static void EmitDictionarySetAllBody(
        ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenDictionaryField woven)
    {
        bool isAggregate = woven.KeyKind == ElementMarshalKind.Aggregate ||
                           woven.ValueKind == ElementMarshalKind.Aggregate;
        bool isSerializedReference =
            woven.ValueKind == ElementMarshalKind.SerializedReference;
        bool isReferenceAggregate =
            woven.ValueAggregateCodec?.ContainsSerializedReferences == true;
        bool isReference = woven.ValueKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ValueKind switch
        {
            ElementMarshalKind.AssetRef => api.WriteWholeDictionaryAssetRefs,
            ElementMarshalKind.NodeRef => api.WriteWholeDictionaryNodeRefs,
            ElementMarshalKind.ComponentRef => api.WriteWholeDictionaryComponentRefs,
            ElementMarshalKind.SerializedReference =>
                api.WriteWholeSerializedReferenceDictionary,
            _ => api.WriteWholeDictionaryValue,
        };
        if (isAggregate && !isSerializedReference)
        {
            open = isReferenceAggregate
                ? api.WriteWholeReferenceAggregateDictionary
                : api.WriteWholeAggregateDictionary;
        }

        ILProcessor il = setAll.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldc_I4, (int)woven.KeyTag);
        if (isSerializedReference)
        {
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            il.Emit(OpCodes.Ldarg_1);
        }
        else if (isReferenceAggregate)
        {
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            il.Emit(OpCodes.Ldarg_1);
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                woven.ValueAggregateCodec!,
                woven.ValueType);
        }
        else if (isAggregate)
        {
            il.Emit(OpCodes.Ldc_I4, (int)woven.ValueTag);
            il.Emit(OpCodes.Ldarg_1);
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.KeyAggregateCodec, woven.KeyType);
            EmitOptionalAggregateCodecDelegates(
                module, il, woven.ValueAggregateCodec, woven.ValueType);
        }
        else
        {
            if (!isReference)
            {
                il.Emit(OpCodes.Ldc_I4, (int)woven.ValueTag);
            }
            il.Emit(OpCodes.Ldarg_1);
        }
        il.Emit(OpCodes.Call, GenericMethodOver(open, woven.KeyType, woven.ValueType));
        il.Emit(OpCodes.Ret);
    }

    private static void CreateSetForwarders(
        ModuleDefinition module, WeaveApi api, WovenSetField woven)
    {
        if (woven.AggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.AggregateCodec);
        }
        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        GenericInstanceType shimType = MakeClosedType(
            module, api.AcaciaScriptHashSetDef, woven.ElementType);

        var cache = new FieldDefinition(
            $"<{field.Name}>k__HashSetShimCache", FieldAttributes.Private, shimType);
        woven.DeclaringType.Fields.Add(cache);
        woven.ShimCache = cache;

        var getter = new MethodDefinition(
            $"<{field.Name}>k__HashSetShim",
            visibility | MethodAttributes.HideBySig,
            shimType);
        EmitSetShimGetterBody(module, api, getter, woven, cache);
        woven.DeclaringType.Methods.Add(getter);
        woven.ShimGetter = getter;

        var setAll = new MethodDefinition(
            $"<{field.Name}>k__HashSetSetAll",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setAll.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, field.FieldType));
        EmitSetSetAllBody(module, api, setAll, woven);
        woven.DeclaringType.Methods.Add(setAll);
        woven.SetAll = setAll;
    }

    private static void EmitSetShimGetterBody(
        ModuleDefinition module,
        WeaveApi api, MethodDefinition getter, WovenSetField woven, FieldDefinition cache)
    {
        bool isReference = woven.ElementKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ElementKind switch
        {
            ElementMarshalKind.Aggregate when
                woven.AggregateCodec!.ContainsSerializedReferences =>
                api.CreateReferenceAggregateHashSetShim,
            ElementMarshalKind.Aggregate => api.CreateAggregateHashSetShim,
            ElementMarshalKind.AssetRef => api.CreateAssetRefHashSetShim,
            ElementMarshalKind.NodeRef => api.CreateNodeRefHashSetShim,
            ElementMarshalKind.ComponentRef => api.CreateComponentRefHashSetShim,
            ElementMarshalKind.SerializedReference => api.CreateSerializedReferenceHashSetShim,
            _ => api.CreateHashSetShim,
        };
        MethodReference create = GenericMethodOver(open, woven.ElementType);

        ILProcessor il = getter.Body.GetILProcessor();
        var reload = Instruction.Create(OpCodes.Ldarg_0);
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Brtrue_S, reload));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldarg_0));
        il.Append(Instruction.Create(OpCodes.Ldc_I4, checked((int)woven.FieldId)));
        il.Append(Instruction.Create(OpCodes.Ldstr, woven.Field.Name));
        if (woven.ElementKind == ElementMarshalKind.Aggregate)
        {
            if (woven.AggregateCodec!.ContainsSerializedReferences)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    il,
                    woven.AggregateCodec,
                    woven.ElementType);
            }
            else
            {
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Encode,
                    woven.ElementType,
                    new ArrayType(module.TypeSystem.Byte));
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Decode,
                    new ArrayType(module.TypeSystem.Byte),
                    woven.ElementType);
            }
        }
        else if (!isReference)
        {
            il.Append(Instruction.Create(OpCodes.Ldc_I4, (int)woven.ElementTag));
        }
        il.Append(Instruction.Create(OpCodes.Call, create));
        il.Append(Instruction.Create(OpCodes.Stfld, cache));
        il.Append(reload);
        il.Append(Instruction.Create(OpCodes.Ldfld, cache));
        il.Append(Instruction.Create(OpCodes.Ret));
    }

    private static void EmitSetSetAllBody(
        ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenSetField woven)
    {
        bool isReference = woven.ElementKind is
            ElementMarshalKind.AssetRef or ElementMarshalKind.NodeRef or
            ElementMarshalKind.ComponentRef or ElementMarshalKind.SerializedReference;
        MethodReference open = woven.ElementKind switch
        {
            ElementMarshalKind.Aggregate when
                woven.AggregateCodec!.ContainsSerializedReferences =>
                api.WriteWholeReferenceAggregateHashSet,
            ElementMarshalKind.Aggregate => api.WriteWholeAggregateHashSet,
            ElementMarshalKind.AssetRef => api.WriteWholeHashSetAssetRefs,
            ElementMarshalKind.NodeRef => api.WriteWholeHashSetNodeRefs,
            ElementMarshalKind.ComponentRef => api.WriteWholeHashSetComponentRefs,
            ElementMarshalKind.SerializedReference => api.WriteWholeSerializedReferenceHashSet,
            _ => api.WriteWholeHashSetValue,
        };

        ILProcessor il = setAll.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        if (woven.ElementKind == ElementMarshalKind.Aggregate)
        {
            il.Emit(OpCodes.Ldarg_1);
            if (woven.AggregateCodec!.ContainsSerializedReferences)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    il,
                    woven.AggregateCodec,
                    woven.ElementType);
            }
            else
            {
                EmitAggregateCodecDelegate(
                    module,
                    il,
                    woven.AggregateCodec.Encode,
                    woven.ElementType,
                    new ArrayType(module.TypeSystem.Byte));
            }
        }
        else
        {
            if (!isReference)
            {
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
            }
            il.Emit(OpCodes.Ldarg_1);
        }
        il.Emit(OpCodes.Call, GenericMethodOver(open, woven.ElementType));
        il.Emit(OpCodes.Ret);
    }

    /// <summary>
    /// A <see cref="MethodReference"/> to a member of a generic type instantiated at
    /// <paramref name="elementType"/> — the shim's <c>AcaciaScriptList&lt;T&gt;</c>
    /// and nested <c>Enumerator</c> members. The member's return/parameter types keep
    /// the open type's generic parameters, which Cecil resolves against the closed
    /// declaring type when the reference is written.
    /// </summary>
    private static MethodReference MakeMemberRef(
        ModuleDefinition module, MethodDefinition memberDefinition, params TypeReference[] typeArguments)
    {
        MethodReference imported = module.ImportReference(memberDefinition);
        var closed = new GenericInstanceType(imported.DeclaringType);
        foreach (TypeReference typeArgument in typeArguments)
        {
            closed.GenericArguments.Add(typeArgument);
        }

        var reference = new MethodReference(imported.Name, imported.ReturnType, closed)
        {
            HasThis = imported.HasThis,
            ExplicitThis = imported.ExplicitThis,
            CallingConvention = imported.CallingConvention,
        };
        foreach (ParameterDefinition parameter in imported.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }

        foreach (GenericParameter generic in imported.GenericParameters)
        {
            reference.GenericParameters.Add(new GenericParameter(generic.Name, reference));
        }

        return reference;
    }

    /// <summary>A closed <c>GenericInstanceType</c> of a generic type at one element type.</summary>
    private static GenericInstanceType MakeClosedType(
        ModuleDefinition module, TypeDefinition typeDefinition, params TypeReference[] typeArguments)
    {
        var closed = new GenericInstanceType(module.ImportReference(typeDefinition));
        foreach (TypeReference typeArgument in typeArguments)
        {
            closed.GenericArguments.Add(typeArgument);
        }
        return closed;
    }

    // ------------------------------------------------------------------
    // Call-site rewrite
    // ------------------------------------------------------------------

    /// <summary>
    /// Constructor stores are only removable when they are the compiler-emitted
    /// realization of a declaration initializer that the manifest captured as a
    /// native default. An explicit constructor-body assignment is ordinary C#
    /// behavior; silently dropping it would corrupt semantics. The source
    /// generator diagnoses those writes from syntax, while this IL-level check is
    /// the defense in depth that also covers hand-authored or stale manifests.
    /// </summary>
}
