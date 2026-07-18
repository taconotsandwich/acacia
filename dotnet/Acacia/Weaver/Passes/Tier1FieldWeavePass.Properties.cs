using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void CreateProperty(ModuleDefinition module, WeaveApi api, WovenField woven)
    {
        FieldDefinition field = woven.Field;
        TypeReference fieldType = field.FieldType;
        MethodAttributes visibility = AccessorVisibility(field);

        if (woven.Kind == FieldWeaveKind.StringDynamic)
        {
            // The per-instance read cache backing the woven string. An unspeakable
            // angle-bracket name never collides with a user identifier, and the
            // field is added after the rewrite set was captured, so its accessor
            // ldflda is never scanned and it is not itself a weave target.
            var cacheField = new FieldDefinition(
                $"<{field.Name}>k__ScriptStringFieldCache",
                FieldAttributes.Private,
                api.ScriptStringFieldCache);
            woven.DeclaringType.Fields.Add(cacheField);
            woven.CacheField = cacheField;
        }

        var getter = new MethodDefinition(
            "get_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            fieldType);
        EmitGetterBody(module, api, getter, woven);
        woven.DeclaringType.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + field.Name,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, fieldType));
        EmitSetterBody(module, api, setter, woven);
        woven.DeclaringType.Methods.Add(setter);

        var property = new PropertyDefinition(field.Name, PropertyAttributes.None, fieldType)
        {
            GetMethod = getter,
            SetMethod = setter,
        };

        // Preserve the field's tooling attributes (SerializeField, Range, Tooltip,
        // Header, ...) by moving them onto the property so reflection-based tooling
        // still sees them on the same-named member.
        foreach (CustomAttribute attribute in field.CustomAttributes)
        {
            property.CustomAttributes.Add(attribute);
        }

        woven.DeclaringType.Properties.Add(property);
        woven.Getter = getter;
        woven.Setter = setter;
    }

    private static void EmitGetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition getter, WovenField woven)
    {
        ILProcessor il = getter.Body.GetILProcessor();

        if (woven.Kind == FieldWeaveKind.StringDynamic)
        {
            // return this.ReadStringField(ref this.<cache>, "Name");
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldflda, woven.CacheField);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Call, api.ReadStringField);
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Call, ReferenceReadMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind != FieldWeaveKind.Value)
        {
            // Reference read: `return this.Read*RefField<T>(offset);`. The helper
            // reads the 16-byte GUID slot and materializes the live target.
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Call, ReferenceReadMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Ldc_I4, woven.Size);

        var read = new GenericInstanceMethod(api.ReadFixedField);
        read.GenericArguments.Add(module.ImportReference(woven.Field.FieldType));
        il.Emit(OpCodes.Call, read);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitSetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition setter, WovenField woven)
    {
        ILProcessor il = setter.Body.GetILProcessor();

        if (woven.Kind == FieldWeaveKind.StringDynamic)
        {
            // this.WriteStringField(ref this.<cache>, "Name", value);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldflda, woven.CacheField);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, api.WriteStringField);
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, ReferenceWriteMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        if (woven.Kind != FieldWeaveKind.Value)
        {
            // Reference write: `this.Write*RefField(offset, value);`. The node and
            // component helpers take the base Node/Component (an implicit upcast of
            // the more-derived field type); the asset helper is generic.
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, ReferenceWriteMethod(module, api, woven));
            il.Emit(OpCodes.Ret);
            return;
        }

        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Ldc_I4, woven.Size);
        il.Emit(OpCodes.Ldarg_1);

        var write = new GenericInstanceMethod(api.WriteFixedField);
        write.GenericArguments.Add(module.ImportReference(woven.Field.FieldType));
        il.Emit(OpCodes.Call, write);
        il.Emit(OpCodes.Ret);
    }

    /// <summary>
    /// The reference-read accessor for a woven ref field. Asset, node, and
    /// component reads are generic (instantiated with the asset type or the field
    /// type); the instantiation's return type is exactly the property type.
    /// </summary>
    private static MethodReference ReferenceReadMethod(ModuleDefinition module, WeaveApi api, WovenField woven)
    {
        MethodReference open = woven.Kind switch
        {
            FieldWeaveKind.AssetRef => api.ReadAssetRefField,
            FieldWeaveKind.NodeRef => api.ReadNodeRefField,
            FieldWeaveKind.ComponentRef => api.ReadComponentRefField,
            FieldWeaveKind.SerializedReference => api.ReadSerializedReferenceField,
            _ => throw new WeaverException($"non-reference field routed to reference read: {woven.Field.FullName}"),
        };

        var generic = new GenericInstanceMethod(open);
        generic.GenericArguments.Add(module.ImportReference(woven.ReferenceElement));
        return generic;
    }

    /// <summary>
    /// The reference-write accessor for a woven ref field. The asset write is
    /// generic (its parameter is <c>AssetRef&lt;T&gt;</c>); the node and component
    /// writes are non-generic and take the base <c>Node</c>/<c>Component</c>.
    /// </summary>
    private static MethodReference ReferenceWriteMethod(ModuleDefinition module, WeaveApi api, WovenField woven)
    {
        switch (woven.Kind)
        {
            case FieldWeaveKind.AssetRef:
                var generic = new GenericInstanceMethod(api.WriteAssetRefField);
                generic.GenericArguments.Add(module.ImportReference(woven.ReferenceElement));
                return generic;
            case FieldWeaveKind.NodeRef:
                return api.WriteNodeRefField;
            case FieldWeaveKind.ComponentRef:
                return api.WriteComponentRefField;
            case FieldWeaveKind.SerializedReference:
                var serialized = new GenericInstanceMethod(api.WriteSerializedReferenceField);
                serialized.GenericArguments.Add(module.ImportReference(woven.ReferenceElement));
                return serialized;
            default:
                throw new WeaverException($"non-reference field routed to reference write: {woven.Field.FullName}");
        }
    }

    private static MethodAttributes AccessorVisibility(FieldDefinition field)
    {
        if (field.IsPublic)
        {
            return MethodAttributes.Public;
        }

        if (field.IsFamily)
        {
            return MethodAttributes.Family;
        }

        if (field.IsFamilyOrAssembly)
        {
            return MethodAttributes.FamORAssem;
        }

        if (field.IsFamilyAndAssembly)
        {
            return MethodAttributes.FamANDAssem;
        }

        if (field.IsAssembly)
        {
            return MethodAttributes.Assembly;
        }

        return MethodAttributes.Private;
    }

    // ------------------------------------------------------------------
    // Array forwarder synthesis
    // ------------------------------------------------------------------

    /// <summary>
    /// Synthesize the four per-field forwarders a woven array field's rewritten
    /// call sites target — element get, element set, length, and whole-array
    /// assignment — each an instance method with the field's visibility whose body
    /// calls the matching <c>AcaciaScript</c> array helper. The rewrite fuses
    /// <c>ldfld arr; …; ldelem</c> into <c>this.&lt;arr&gt;k__ArrayGet(index)</c>
    /// and so on, keeping the object reference the <c>ldfld</c> would have consumed
    /// as the forwarder-call receiver, so cross-instance access stays correct.
    /// </summary>
    private static void CreateArrayForwarders(ModuleDefinition module, WeaveApi api, WovenArrayField woven)
    {
        if (woven.AggregateCodec is not null)
        {
            CreateAggregateRoleCodecMethods(module, api, woven.DeclaringType, woven.AggregateCodec);
        }
        FieldDefinition field = woven.Field;
        MethodAttributes visibility = AccessorVisibility(field);
        TypeReference elementType = woven.ElementType;
        TypeReference arrayType = field.FieldType;

        var getter = new MethodDefinition(
            $"<{field.Name}>k__ArrayGet",
            visibility | MethodAttributes.HideBySig,
            elementType);
        getter.Parameters.Add(new ParameterDefinition("index", ParameterAttributes.None, module.TypeSystem.Int32));
        EmitArrayGetterBody(module, api, getter, woven);
        woven.DeclaringType.Methods.Add(getter);
        woven.Getter = getter;

        var setter = new MethodDefinition(
            $"<{field.Name}>k__ArraySet",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition("index", ParameterAttributes.None, module.TypeSystem.Int32));
        setter.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, elementType));
        EmitArraySetterBody(module, api, setter, woven);
        woven.DeclaringType.Methods.Add(setter);
        woven.Setter = setter;

        var length = new MethodDefinition(
            $"<{field.Name}>k__ArrayLen",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Int32);
        EmitArrayLengthBody(module, api, length, woven);
        woven.DeclaringType.Methods.Add(length);
        woven.Length = length;

        var setAll = new MethodDefinition(
            $"<{field.Name}>k__ArraySetAll",
            visibility | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setAll.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, arrayType));
        EmitArraySetAllBody(module, api, setAll, woven);
        woven.DeclaringType.Methods.Add(setAll);
        woven.SetAll = setAll;
    }

    private static void EmitArrayGetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition getter, WovenArrayField woven)
    {
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldarg_1);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.Aggregate:
                if (woven.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        woven.AggregateCodec,
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.ReadReferenceAggregateArrayElement,
                        woven.ElementType));
                }
                else
                {
                    EmitAggregateCodecDelegate(
                        module,
                        il,
                        woven.AggregateCodec.Decode,
                        new ArrayType(module.TypeSystem.Byte),
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.ReadAggregateArrayElement, woven.ElementType));
                }
                break;
            case ElementMarshalKind.String:
                il.Emit(OpCodes.Call, api.ReadArrayElementString);
                break;
            case ElementMarshalKind.AssetRef:
                il.Emit(OpCodes.Call, GenericMethodOver(api.ReadArrayElementAssetRef, woven.RefTypeArg));
                break;
            case ElementMarshalKind.NodeRef:
                il.Emit(OpCodes.Call, GenericMethodOver(api.ReadArrayElementNode, woven.RefTypeArg));
                break;
            case ElementMarshalKind.ComponentRef:
                il.Emit(OpCodes.Call, GenericMethodOver(api.ReadArrayElementComponent, woven.RefTypeArg));
                break;
            case ElementMarshalKind.SerializedReference:
                il.Emit(OpCodes.Call, GenericMethodOver(
                    api.ReadSerializedReferenceArrayElement,
                    woven.ElementType));
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Call, GenericArrayHelper(module, api.ReadArrayElementValue, woven));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    private static void EmitArraySetterBody(ModuleDefinition module, WeaveApi api, MethodDefinition setter, WovenArrayField woven)
    {
        ILProcessor il = setter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        il.Emit(OpCodes.Ldarg_1);
        switch (woven.ElementKind)
        {
            case ElementMarshalKind.Aggregate:
                il.Emit(OpCodes.Ldarg_2);
                if (woven.AggregateCodec!.ContainsSerializedReferences)
                {
                    EmitReferenceAggregateCodecDelegates(
                        module,
                        il,
                        woven.AggregateCodec,
                        woven.ElementType);
                    il.Emit(OpCodes.Call, GenericMethodOver(
                        api.WriteReferenceAggregateArrayElement,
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
                        api.WriteAggregateArrayElement, woven.ElementType));
                }
                break;
            case ElementMarshalKind.String:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, api.WriteArrayElementString);
                break;
            case ElementMarshalKind.AssetRef:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteArrayElementAssetRef, woven.RefTypeArg));
                break;
            case ElementMarshalKind.NodeRef:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, api.WriteArrayElementNodeRef);
                break;
            case ElementMarshalKind.ComponentRef:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, api.WriteArrayElementComponentRef);
                break;
            case ElementMarshalKind.SerializedReference:
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, GenericMethodOver(
                    api.WriteSerializedReferenceArrayElement,
                    woven.ElementType));
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Ldarg_2);
                il.Emit(OpCodes.Call, GenericArrayHelper(module, api.WriteArrayElementValue, woven));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    private static void EmitArrayLengthBody(ModuleDefinition module, WeaveApi api, MethodDefinition length, WovenArrayField woven)
    {
        ILProcessor il = length.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldstr, woven.Field.Name);
        if (woven.AggregateCodec?.ContainsSerializedReferences == true)
        {
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                woven.AggregateCodec,
                woven.ElementType);
            il.Emit(OpCodes.Call, GenericMethodOver(
                api.ReadReferenceAggregateArrayLength,
                woven.ElementType));
        }
        else
        {
            il.Emit(OpCodes.Call, api.ReadArrayLength);
        }
        il.Emit(OpCodes.Ret);
    }

    private static void EmitArraySetAllBody(ModuleDefinition module, WeaveApi api, MethodDefinition setAll, WovenArrayField woven)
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
                        api.WriteWholeReferenceAggregateArray,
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
                        api.WriteWholeAggregateArray, woven.ElementType));
                }
                break;
            case ElementMarshalKind.String:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, api.WriteArrayStringValue);
                break;
            case ElementMarshalKind.AssetRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(api.WriteArrayAssetRefValue, woven.RefTypeArg));
                break;
            case ElementMarshalKind.NodeRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, api.WriteArrayNodeRefValue);
                break;
            case ElementMarshalKind.ComponentRef:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, api.WriteArrayComponentRefValue);
                break;
            case ElementMarshalKind.SerializedReference:
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericMethodOver(
                    api.WriteWholeSerializedReferenceArray,
                    woven.ElementType));
                break;
            default:
                il.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                il.Emit(OpCodes.Ldarg_1);
                il.Emit(OpCodes.Call, GenericArrayHelper(module, api.WriteArrayValue, woven));
                break;
        }

        il.Emit(OpCodes.Ret);
    }

    /// <summary>
    /// Instantiate an open generic array helper (<c>ReadArrayElementValue&lt;T&gt;</c>
    /// and friends) at the field's element type.
    /// </summary>
    private static MethodReference GenericArrayHelper(ModuleDefinition module, MethodReference open, WovenArrayField woven)
        => GenericMethodOver(open, woven.ElementType);

    /// <summary>Instantiate an open generic method at a single explicit type argument.</summary>
    private static MethodReference GenericMethodOver(MethodReference open, params TypeReference[] typeArguments)
    {
        var generic = new GenericInstanceMethod(open);
        foreach (TypeReference typeArgument in typeArguments)
        {
            generic.GenericArguments.Add(typeArgument);
        }
        return generic;
    }

    // ------------------------------------------------------------------
    // List shim-getter + set-all synthesis
    // ------------------------------------------------------------------

    /// <summary>
    /// Synthesize the per-field members a woven <c>List&lt;T&gt;</c>'s rewritten call
    /// sites target: a lazily-bound cache field holding the live
    /// <c>AcaciaScriptList&lt;T&gt;</c> view, a shim getter each rewritten
    /// <c>ldfld</c> becomes a call to, and a whole-list set-all forwarder for
    /// <c>field = new List&lt;T&gt;{ ... }</c>/<c>field = null</c>. The getter caches
    /// the view on the instance so a hot loop that reads the field repeatedly does
    /// not allocate a fresh shim each time; a fresh managed instance (hot reload,
    /// clone) starts with a null cache and re-binds.
    /// </summary>
}
