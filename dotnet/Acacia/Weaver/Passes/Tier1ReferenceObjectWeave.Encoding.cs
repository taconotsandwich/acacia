using System.Collections.Generic;
using System.Linq;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static string PrepareReferenceCollectionScratch(FieldDefinition field)
    {
        string memberName = field.Name;
        field.Name = $"<{memberName}>k__AcaciaReferenceCollectionScratch";
        field.Attributes |= FieldAttributes.NotSerialized;
        return memberName;
    }

    private static MethodDefinition CreateReferenceRoleValueEncoder(
        ModuleDefinition module,
        TypeDefinition owner,
        string memberName,
        TypeReference valueType,
        byte tag,
        AggregateRoleCodec? aggregateCodec,
        bool isHashRole,
        TypeReference valueWriterType,
        MethodReference writeCollectionValue,
        MethodReference writeReferenceAggregateCollectionValue)
    {
        var method = new MethodDefinition(
            $"<{memberName}>k__ReferenceValueEncode",
            MethodAttributes.Family | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        method.Parameters.Add(new ParameterDefinition(
            "writer", ParameterAttributes.None, valueWriterType));
        method.Parameters.Add(new ParameterDefinition(
            "value", ParameterAttributes.None, valueType));
        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldarg_1);
        if (aggregateCodec?.ContainsSerializedReferences == true)
        {
            EmitReferenceAggregateCodecDelegates(
                module,
                il,
                aggregateCodec,
                valueType);
        }
        else
        {
            il.Emit(OpCodes.Ldc_I4, (int)tag);
            EmitOptionalAggregateCodecDelegates(
                module, il, aggregateCodec, valueType);
        }
        il.Emit(OpCodes.Ldc_I4, isHashRole ? 1 : 0);
        il.Emit(
            OpCodes.Callvirt,
            GenericMethodOver(
                aggregateCodec?.ContainsSerializedReferences == true
                    ? writeReferenceAggregateCollectionValue
                    : writeCollectionValue,
                valueType));
        il.Emit(OpCodes.Ret);
        owner.Methods.Add(method);
        return method;
    }

    private static MethodDefinition CreateReferenceCaptureMethod(
        ModuleDefinition module,
        ReferenceObjectWeavePlan plan,
        string methodName,
        TypeReference writerType,
        MethodReference beginPayload,
        MethodReference writeFixedValue,
        MethodReference writeFixedValueBoxed,
        MethodReference writeFixedReference,
        MethodReference writeDynamicString,
        MethodReference writeDynamicArray,
        MethodReference getDetachedList,
        MethodReference getDetachedDictionary,
        MethodReference getDetachedSet,
        MethodReference writeDynamicList,
        MethodReference writeDynamicDictionary,
        MethodReference writeDynamicSet,
        MethodAttributes attributes)
    {
        var method = new MethodDefinition(
            methodName,
            attributes,
            module.TypeSystem.Void);
        method.Parameters.Add(new ParameterDefinition(
            "writer",
            ParameterAttributes.None,
            writerType));

        ManifestDynamicField[] dynamicFields = plan.Manifest.DynamicFields
            .OrderBy(field => field.Name, StringComparer.Ordinal)
            .ToArray();
        string[] dynamicNames = dynamicFields.Select(field => field.Name).ToArray();
        uint[] dynamicFieldIds = dynamicFields
            .Select(field => CanonicalFieldId(plan.Manifest, field.Name))
            .ToArray();
        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Ldc_I8, unchecked((long)plan.Manifest.TypeId));
        il.Emit(OpCodes.Ldc_I4, ComputeBlobSize(plan.Manifest.FixedFields));
        il.Emit(OpCodes.Ldc_I4, dynamicFieldIds.Length);
        il.Emit(OpCodes.Newarr, module.TypeSystem.UInt32);
        for (int index = 0; index < dynamicFieldIds.Length; index++)
        {
            il.Emit(OpCodes.Dup);
            il.Emit(OpCodes.Ldc_I4, index);
            il.Emit(OpCodes.Ldc_I4, checked((int)dynamicFieldIds[index]));
            il.Emit(OpCodes.Stelem_I4);
        }
        il.Emit(OpCodes.Ldc_I4, dynamicNames.Length);
        il.Emit(OpCodes.Newarr, module.TypeSystem.String);
        for (int index = 0; index < dynamicNames.Length; index++)
        {
            il.Emit(OpCodes.Dup);
            il.Emit(OpCodes.Ldc_I4, index);
            il.Emit(OpCodes.Ldstr, dynamicNames[index]);
            il.Emit(OpCodes.Stelem_Ref);
        }
        il.Emit(OpCodes.Callvirt, beginPayload);
        foreach (ReferenceScratchFieldPlan field in plan.Fields)
        {
            WovenField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldfld, woven.Field);
            if (woven.Kind == FieldWeaveKind.SerializedReference)
            {
                if (ContainsOpenCecilType(woven.Field.FieldType))
                    il.Emit(OpCodes.Box, woven.Field.FieldType);
                il.Emit(OpCodes.Callvirt, writeFixedReference);
            }
            else if (ContainsOpenCecilType(woven.Field.FieldType))
            {
                il.Emit(OpCodes.Box, woven.Field.FieldType);
                il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
                il.Emit(OpCodes.Ldtoken, field.EffectiveFieldType);
                il.Emit(OpCodes.Call, module.ImportReference(
                    typeof(Type).GetMethod(
                        nameof(Type.GetTypeFromHandle),
                        new[] { typeof(RuntimeTypeHandle) })!));
                il.Emit(OpCodes.Callvirt, writeFixedValueBoxed);
            }
            else
            {
                il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
                var genericWrite = new GenericInstanceMethod(writeFixedValue);
                genericWrite.GenericArguments.Add(module.ImportReference(woven.Field.FieldType));
                il.Emit(OpCodes.Callvirt, genericWrite);
            }
        }
        foreach (ReferenceDynamicStringFieldPlan field in plan.DynamicStrings)
        {
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)field.Woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldfld, field.Woven.Field);
            il.Emit(OpCodes.Callvirt, writeDynamicString);
        }
        foreach (ReferenceArrayFieldPlan field in plan.Arrays)
        {
            WovenArrayField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldfld, woven.Field);
            EmitReferenceValueEncoderDelegate(
                module, il, field.ValueEncoder, woven.ElementType);
            il.Emit(
                OpCodes.Callvirt,
                GenericMethodOver(writeDynamicArray, woven.ElementType));
        }
        foreach (ReferenceListFieldPlan field in plan.Lists)
        {
            WovenListField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, woven.ShimGetter);
            il.Emit(
                OpCodes.Call,
                GenericMethodOver(getDetachedList, woven.ElementType));
            EmitReferenceValueEncoderDelegate(
                module, il, field.ValueEncoder, woven.ElementType);
            il.Emit(
                OpCodes.Callvirt,
                GenericMethodOver(writeDynamicList, woven.ElementType));
        }
        foreach (ReferenceDictionaryFieldPlan field in plan.Dictionaries)
        {
            WovenDictionaryField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, woven.ShimGetter);
            il.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    getDetachedDictionary, woven.KeyType, woven.ValueType));
            EmitReferenceValueEncoderDelegate(
                module, il, field.KeyValueEncoder, woven.KeyType);
            EmitReferenceValueEncoderDelegate(
                module, il, field.ValueEncoder, woven.ValueType);
            il.Emit(
                OpCodes.Callvirt,
                GenericMethodOver(
                    writeDynamicDictionary, woven.KeyType, woven.ValueType));
        }
        foreach (ReferenceSetFieldPlan field in plan.Sets)
        {
            WovenSetField woven = field.Woven;
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldstr, field.Manifest.Name);
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, woven.ShimGetter);
            il.Emit(
                OpCodes.Call,
                GenericMethodOver(getDetachedSet, woven.ElementType));
            EmitReferenceValueEncoderDelegate(
                module, il, field.ValueEncoder, woven.ElementType);
            il.Emit(
                OpCodes.Callvirt,
                GenericMethodOver(writeDynamicSet, woven.ElementType));
        }
        foreach (WovenAggregateField aggregate in plan.Aggregates)
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldarg_1);
            il.Emit(OpCodes.Call, aggregate.ReferenceCaptureHelper);
        }
        il.Emit(OpCodes.Ret);
        plan.Type.Methods.Add(method);
        plan.CapturePayload = method;
        return method;
    }

    private static void EmitReferenceValueEncoderDelegate(
        ModuleDefinition module,
        ILProcessor il,
        MethodDefinition method,
        TypeReference valueType)
    {
        TypeDefinition delegateDefinition = WeaveApi.ResolveEngineType(
            module,
            "Acacia.Engine.AcaciaReferenceValueEncoder`1",
            out bool delegateLocal);
        TypeReference delegateOpen = delegateLocal
            ? delegateDefinition
            : module.ImportReference(delegateDefinition);
        var delegateType = new GenericInstanceType(delegateOpen);
        delegateType.GenericArguments.Add(valueType);
        var constructor = new MethodReference(
            ".ctor", module.TypeSystem.Void, delegateType)
        {
            HasThis = true,
        };
        constructor.Parameters.Add(new ParameterDefinition(module.TypeSystem.Object));
        constructor.Parameters.Add(new ParameterDefinition(module.TypeSystem.IntPtr));
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ldftn, method);
        il.Emit(OpCodes.Newobj, constructor);
    }

    private static int ComputeBlobSize(IReadOnlyList<ManifestField> fields)
    {
        if (fields.Count == 0)
        {
            return 0;
        }
        int[] offsets = ComputeLayout(fields);
        int unalignedSize = checked(offsets[^1] + fields[^1].Size);
        int alignment = fields.Max(field => field.Align);
        return checked(unalignedSize + (alignment - unalignedSize % alignment) % alignment);
    }

    private static void CreateReferenceDynamicStringProperty(
        ModuleDefinition module,
        ReferenceObjectWeavePlan owner,
        ReferenceDynamicStringFieldPlan fieldPlan,
        MethodReference isDetached,
        MethodReference readDynamicString,
        MethodReference writeDynamicString)
    {
        WovenField woven = fieldPlan.Woven;
        FieldDefinition scratch = woven.Field;
        TypeDefinition physicalOwner = scratch.DeclaringType;
        string propertyName = scratch.Name;
        RenameReferenceScratchField(
            module,
            scratch,
            $"<{propertyName}>k__AcaciaReferenceScratch");
        scratch.Attributes |= FieldAttributes.NotSerialized;
        MethodAttributes visibility = AccessorVisibility(scratch);

        var getter = new MethodDefinition(
            "get_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            scratch.FieldType);
        ILProcessor getterIl = getter.Body.GetILProcessor();
        Instruction attachedRead = getterIl.Create(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldflda, owner.AttachmentField);
        getterIl.Emit(OpCodes.Call, isDetached);
        getterIl.Emit(OpCodes.Brfalse, attachedRead);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldfld, scratch);
        getterIl.Emit(OpCodes.Ret);
        getterIl.Append(attachedRead);
        getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        getterIl.Emit(OpCodes.Ldstr, woven.StorageName);
        getterIl.Emit(OpCodes.Call, readDynamicString);
        getterIl.Emit(OpCodes.Ret);
        physicalOwner.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value", ParameterAttributes.None, scratch.FieldType));
        ILProcessor setterIl = setter.Body.GetILProcessor();
        Instruction attachedWrite = setterIl.Create(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldflda, owner.AttachmentField);
        setterIl.Emit(OpCodes.Call, isDetached);
        setterIl.Emit(OpCodes.Brfalse, attachedWrite);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Stfld, scratch);
        setterIl.Emit(OpCodes.Ret);
        setterIl.Append(attachedWrite);
        setterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        setterIl.Emit(OpCodes.Ldstr, woven.StorageName);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Call, writeDynamicString);
        setterIl.Emit(OpCodes.Ret);
        physicalOwner.Methods.Add(setter);

        var property = new PropertyDefinition(
            propertyName,
            PropertyAttributes.None,
            scratch.FieldType)
        {
            GetMethod = getter,
            SetMethod = setter,
        };
        foreach (CustomAttribute attribute in scratch.CustomAttributes)
            property.CustomAttributes.Add(attribute);
        scratch.CustomAttributes.Clear();
        physicalOwner.Properties.Add(property);
        woven.Getter = getter;
        woven.Setter = setter;
    }

}
