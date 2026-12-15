using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void CreateReferenceCollectionForwarders(
        ModuleDefinition module,
        WeaveApi api,
        ReferenceObjectWeavePlan plan,
        MethodReference isDetached,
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
        ReferenceAggregateRuntimeApi runtime,
        TypeReference valueWriterType,
        MethodReference valueWriterWriteCollectionValue,
        MethodReference valueWriterWriteReferenceAggregateCollectionValue)
    {
        foreach (ReferenceArrayFieldPlan fieldPlan in plan.Arrays)
        {
            WovenArrayField woven = fieldPlan.Woven;
            TypeDefinition physicalOwner = woven.DeclaringType;
            if (woven.AggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.AggregateCodec);
            }
            string memberName = PrepareReferenceCollectionScratch(woven.Field);
            MethodAttributes visibility = AccessorVisibility(woven.Field);
            bool referenceAggregate =
                woven.AggregateCodec?.ContainsSerializedReferences == true;
            MethodReference readLength = GenericMethodOver(
                referenceAggregate
                    ? readReferenceAggregateArrayLength
                    : readArrayLength,
                woven.ElementType);
            MethodReference readElement = GenericMethodOver(
                referenceAggregate
                    ? readReferenceAggregateArrayElement
                    : readArrayElement,
                woven.ElementType);
            MethodReference writeElement = GenericMethodOver(
                referenceAggregate
                    ? writeReferenceAggregateArrayElement
                    : writeArrayElement,
                woven.ElementType);
            MethodReference replaceWhole = GenericMethodOver(
                referenceAggregate
                    ? writeWholeReferenceAggregateArray
                    : writeWholeArray,
                woven.ElementType);

            var getter = new MethodDefinition(
                $"<{memberName}>k__ReferenceArrayGet",
                visibility | MethodAttributes.HideBySig,
                woven.ElementType);
            getter.Parameters.Add(new ParameterDefinition(
                "index", ParameterAttributes.None, module.TypeSystem.Int32));
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction attachedGet = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            getterIl.Emit(OpCodes.Call, isDetached);
            getterIl.Emit(OpCodes.Brfalse, attachedGet);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, woven.Field);
            getterIl.Emit(OpCodes.Ldarg_1);
            getterIl.Emit(OpCodes.Ldelem_Any, woven.ElementType);
            getterIl.Emit(OpCodes.Ret);
            getterIl.Append(attachedGet);
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            getterIl.Emit(OpCodes.Ldarg_1);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    getterIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                getterIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.AggregateCodec, woven.ElementType);
            }
            getterIl.Emit(OpCodes.Call, readElement);
            getterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(getter);
            woven.Getter = getter;

            var setter = new MethodDefinition(
                $"<{memberName}>k__ReferenceArraySet",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setter.Parameters.Add(new ParameterDefinition(
                "index", ParameterAttributes.None, module.TypeSystem.Int32));
            setter.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.ElementType));
            ILProcessor setterIl = setter.Body.GetILProcessor();
            Instruction attachedSet = setterIl.Create(OpCodes.Ldarg_0);
            setterIl.Emit(OpCodes.Ldarg_0);
            setterIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            setterIl.Emit(OpCodes.Call, isDetached);
            setterIl.Emit(OpCodes.Brfalse, attachedSet);
            setterIl.Emit(OpCodes.Ldarg_0);
            setterIl.Emit(OpCodes.Ldfld, woven.Field);
            setterIl.Emit(OpCodes.Ldarg_1);
            setterIl.Emit(OpCodes.Ldarg_2);
            setterIl.Emit(OpCodes.Stelem_Any, woven.ElementType);
            setterIl.Emit(OpCodes.Ret);
            setterIl.Append(attachedSet);
            setterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            setterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setterIl.Emit(OpCodes.Ldarg_1);
            setterIl.Emit(OpCodes.Ldarg_2);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    setterIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                setterIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, setterIl, woven.AggregateCodec, woven.ElementType);
            }
            setterIl.Emit(OpCodes.Call, writeElement);
            setterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setter);
            woven.Setter = setter;

            var length = new MethodDefinition(
                $"<{memberName}>k__ReferenceArrayLength",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Int32);
            ILProcessor lengthIl = length.Body.GetILProcessor();
            Instruction attachedLength = lengthIl.Create(OpCodes.Ldarg_0);
            lengthIl.Emit(OpCodes.Ldarg_0);
            lengthIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            lengthIl.Emit(OpCodes.Call, isDetached);
            lengthIl.Emit(OpCodes.Brfalse, attachedLength);
            lengthIl.Emit(OpCodes.Ldarg_0);
            lengthIl.Emit(OpCodes.Ldfld, woven.Field);
            lengthIl.Emit(OpCodes.Ldlen);
            lengthIl.Emit(OpCodes.Conv_I4);
            lengthIl.Emit(OpCodes.Ret);
            lengthIl.Append(attachedLength);
            lengthIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            lengthIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    lengthIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                lengthIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, lengthIl, woven.AggregateCodec, woven.ElementType);
            }
            lengthIl.Emit(OpCodes.Call, readLength);
            lengthIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(length);
            woven.Length = length;

            var setAll = new MethodDefinition(
                $"<{memberName}>k__ReferenceArraySetAll",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setAll.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.Field.FieldType));
            ILProcessor setAllIl = setAll.Body.GetILProcessor();
            Instruction attachedReplace = setAllIl.Create(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldflda, plan.AttachmentField);
            setAllIl.Emit(OpCodes.Call, isDetached);
            setAllIl.Emit(OpCodes.Brfalse, attachedReplace);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldarg_1);
            setAllIl.Emit(OpCodes.Stfld, woven.Field);
            setAllIl.Emit(OpCodes.Ret);
            setAllIl.Append(attachedReplace);
            setAllIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            setAllIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setAllIl.Emit(OpCodes.Ldarg_1);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    setAllIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                setAllIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, setAllIl, woven.AggregateCodec, woven.ElementType);
            }
            setAllIl.Emit(OpCodes.Call, replaceWhole);
            setAllIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setAll);
            woven.SetAll = setAll;
            woven.Snapshot = CreateReferenceArraySnapshot(
                module, plan, fieldPlan, memberName, visibility, isDetached, runtime);

            fieldPlan.ValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName,
                woven.ElementType,
                woven.ElementTag,
                woven.AggregateCodec,
                isHashRole: false,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
        }

        foreach (ReferenceListFieldPlan fieldPlan in plan.Lists)
        {
            WovenListField woven = fieldPlan.Woven;
            TypeDefinition physicalOwner = woven.DeclaringType;
            if (woven.AggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.AggregateCodec);
            }
            string memberName = PrepareReferenceCollectionScratch(woven.Field);
            MethodAttributes visibility = AccessorVisibility(woven.Field);
            bool referenceAggregate =
                woven.AggregateCodec?.ContainsSerializedReferences == true;
            GenericInstanceType viewType = MakeClosedType(
                module, api.AcaciaScriptListDef, woven.ElementType);
            var cache = new FieldDefinition(
                $"<{memberName}>k__ReferenceListViewCache",
                FieldAttributes.Family | FieldAttributes.NotSerialized,
                viewType);
            physicalOwner.Fields.Add(cache);
            woven.ShimCache = cache;

            var getter = new MethodDefinition(
                $"<{memberName}>k__ReferenceListView",
                visibility | MethodAttributes.HideBySig,
                viewType);
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction reload = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Brtrue, reload);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    getterIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                getterIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.AggregateCodec, woven.ElementType);
            }
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, woven.Field);
            getterIl.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    referenceAggregate
                        ? createReferenceAggregateListView
                        : createListView,
                    woven.ElementType));
            getterIl.Emit(OpCodes.Stfld, cache);
            getterIl.Append(reload);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(getter);
            woven.ShimGetter = getter;

            var setAll = new MethodDefinition(
                $"<{memberName}>k__ReferenceListSetAll",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setAll.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.Field.FieldType));
            ILProcessor setAllIl = setAll.Body.GetILProcessor();
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Call, getter);
            setAllIl.Emit(OpCodes.Ldarg_1);
            setAllIl.Emit(
                OpCodes.Call,
                GenericMethodOver(writeListView, woven.ElementType));
            setAllIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setAll);
            woven.SetAll = setAll;

            fieldPlan.ValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName,
                woven.ElementType,
                woven.ElementTag,
                woven.AggregateCodec,
                isHashRole: false,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
        }

        foreach (ReferenceDictionaryFieldPlan fieldPlan in plan.Dictionaries)
        {
            WovenDictionaryField woven = fieldPlan.Woven;
            TypeDefinition physicalOwner = woven.DeclaringType;
            if (woven.KeyAggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.KeyAggregateCodec);
            }
            if (woven.ValueAggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.ValueAggregateCodec);
            }
            string memberName = PrepareReferenceCollectionScratch(woven.Field);
            MethodAttributes visibility = AccessorVisibility(woven.Field);
            bool referenceAggregate =
                woven.ValueAggregateCodec?.ContainsSerializedReferences == true;
            GenericInstanceType viewType = MakeClosedType(
                module,
                api.AcaciaScriptDictionaryDef,
                woven.KeyType,
                woven.ValueType);
            var cache = new FieldDefinition(
                $"<{memberName}>k__ReferenceDictionaryViewCache",
                FieldAttributes.Family | FieldAttributes.NotSerialized,
                viewType);
            physicalOwner.Fields.Add(cache);
            woven.ShimCache = cache;

            var getter = new MethodDefinition(
                $"<{memberName}>k__ReferenceDictionaryView",
                visibility | MethodAttributes.HideBySig,
                viewType);
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction reload = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Brtrue, reload);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            getterIl.Emit(OpCodes.Ldc_I4, (int)woven.KeyTag);
            if (referenceAggregate)
            {
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.KeyAggregateCodec, woven.KeyType);
                EmitReferenceAggregateCodecDelegates(
                    module,
                    getterIl,
                    woven.ValueAggregateCodec!,
                    woven.ValueType);
            }
            else
            {
                getterIl.Emit(OpCodes.Ldc_I4, (int)woven.ValueTag);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.KeyAggregateCodec, woven.KeyType);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.ValueAggregateCodec, woven.ValueType);
            }
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, woven.Field);
            getterIl.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    referenceAggregate
                        ? createReferenceAggregateDictionaryValueView
                        : createDictionaryView,
                    woven.KeyType,
                    woven.ValueType));
            getterIl.Emit(OpCodes.Stfld, cache);
            getterIl.Append(reload);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(getter);
            woven.ShimGetter = getter;

            var setAll = new MethodDefinition(
                $"<{memberName}>k__ReferenceDictionarySetAll",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setAll.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.Field.FieldType));
            ILProcessor setAllIl = setAll.Body.GetILProcessor();
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Call, getter);
            setAllIl.Emit(OpCodes.Ldarg_1);
            setAllIl.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    writeDictionaryView, woven.KeyType, woven.ValueType));
            setAllIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setAll);
            woven.SetAll = setAll;

            fieldPlan.KeyValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName,
                woven.KeyType,
                woven.KeyTag,
                woven.KeyAggregateCodec,
                isHashRole: true,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
            fieldPlan.ValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName + "Value",
                woven.ValueType,
                woven.ValueTag,
                woven.ValueAggregateCodec,
                isHashRole: false,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
        }

        foreach (ReferenceSetFieldPlan fieldPlan in plan.Sets)
        {
            WovenSetField woven = fieldPlan.Woven;
            TypeDefinition physicalOwner = woven.DeclaringType;
            if (woven.AggregateCodec is not null)
            {
                CreateAggregateRoleCodecMethods(
                    module, api, physicalOwner, woven.AggregateCodec);
            }
            string memberName = PrepareReferenceCollectionScratch(woven.Field);
            MethodAttributes visibility = AccessorVisibility(woven.Field);
            bool referenceAggregate =
                woven.AggregateCodec?.ContainsSerializedReferences == true;
            GenericInstanceType viewType = MakeClosedType(
                module, api.AcaciaScriptHashSetDef, woven.ElementType);
            var cache = new FieldDefinition(
                $"<{memberName}>k__ReferenceHashSetViewCache",
                FieldAttributes.Family | FieldAttributes.NotSerialized,
                viewType);
            physicalOwner.Fields.Add(cache);
            woven.ShimCache = cache;

            var getter = new MethodDefinition(
                $"<{memberName}>k__ReferenceHashSetView",
                visibility | MethodAttributes.HideBySig,
                viewType);
            ILProcessor getterIl = getter.Body.GetILProcessor();
            Instruction reload = getterIl.Create(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Brtrue, reload);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            if (referenceAggregate)
            {
                EmitReferenceAggregateCodecDelegates(
                    module,
                    getterIl,
                    woven.AggregateCodec!,
                    woven.ElementType);
            }
            else
            {
                getterIl.Emit(OpCodes.Ldc_I4, (int)woven.ElementTag);
                EmitOptionalAggregateCodecDelegates(
                    module, getterIl, woven.AggregateCodec, woven.ElementType);
            }
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, woven.Field);
            getterIl.Emit(
                OpCodes.Call,
                GenericMethodOver(
                    referenceAggregate
                        ? createReferenceAggregateSetView
                        : createSetView,
                    woven.ElementType));
            getterIl.Emit(OpCodes.Stfld, cache);
            getterIl.Append(reload);
            getterIl.Emit(OpCodes.Ldfld, cache);
            getterIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(getter);
            woven.ShimGetter = getter;

            var setAll = new MethodDefinition(
                $"<{memberName}>k__ReferenceHashSetSetAll",
                visibility | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            setAll.Parameters.Add(new ParameterDefinition(
                "value", ParameterAttributes.None, woven.Field.FieldType));
            ILProcessor setAllIl = setAll.Body.GetILProcessor();
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Ldstr, fieldPlan.Manifest.Name);
            setAllIl.Emit(OpCodes.Ldarg_0);
            setAllIl.Emit(OpCodes.Call, getter);
            setAllIl.Emit(OpCodes.Ldarg_1);
            setAllIl.Emit(
                OpCodes.Call,
                GenericMethodOver(writeSetView, woven.ElementType));
            setAllIl.Emit(OpCodes.Ret);
            physicalOwner.Methods.Add(setAll);
            woven.SetAll = setAll;

            fieldPlan.ValueEncoder = CreateReferenceRoleValueEncoder(
                module,
                physicalOwner,
                memberName,
                woven.ElementType,
                woven.ElementTag,
                woven.AggregateCodec,
                isHashRole: true,
                valueWriterType,
                valueWriterWriteCollectionValue,
                valueWriterWriteReferenceAggregateCollectionValue);
        }
    }

}
