using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void ApplyReferenceAttachmentPlans(
        ModuleDefinition module,
        WeaveApi api,
        IReadOnlyList<ReferenceObjectWeavePlan> plans
    )
    {
        if (plans.Count == 0)
        {
            return;
        }

        TypeDefinition interfaceDefinition = WeaveApi.ResolveEngineType(
            module,
            AcaciaReferenceObjectFullName,
            out bool interfaceLocal
        );
        TypeReference interfaceType = interfaceLocal
            ? interfaceDefinition
            : module.ImportReference(interfaceDefinition);
        TypeDefinition attachmentDefinition = WeaveApi.ResolveEngineType(
            module,
            ReferenceAttachmentFullName,
            out bool attachmentLocal
        );
        TypeReference attachmentType = attachmentLocal
            ? attachmentDefinition
            : module.ImportReference(attachmentDefinition);
        MethodReference bindAttachment = module.ImportReference(
            attachmentDefinition.Methods.Single(method => method.Name == "Bind" && method.Parameters.Count == 5)
        );
        MethodReference invalidateAttachment = module.ImportReference(
            attachmentDefinition.Methods.Single(method => method.Name == "Invalidate" && method.Parameters.Count == 5)
        );

        MethodDefinition interfaceGetter = interfaceDefinition.Methods.Single(method =>
            method.Name == "get_AcaciaReferenceAttachment" && method.Parameters.Count == 0
        );
        MethodDefinition interfaceBind = interfaceDefinition.Methods.Single(method =>
            method.Name == "BindAcaciaReference" && method.Parameters.Count == 5
        );
        MethodDefinition interfaceInvalidate = interfaceDefinition.Methods.Single(method =>
            method.Name == "InvalidateAcaciaReference" && method.Parameters.Count == 5
        );
        MethodDefinition interfaceCapture = interfaceDefinition.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload" && method.Parameters.Count == 1
        );
        MethodDefinition interfaceClear = interfaceDefinition.Methods.Single(method =>
            method.Name == "ClearAcaciaReferenceScratch" && method.Parameters.Count == 0
        );
        TypeDefinition writerDefinition = WeaveApi.ResolveEngineType(
            module,
            ReferencePayloadWriterFullName,
            out bool writerLocal
        );
        TypeReference writerType = writerLocal ? writerDefinition : module.ImportReference(writerDefinition);
        MethodReference beginPayload = module.ImportReference(
            writerDefinition.Methods.Single(method => method.Name == "BeginPayload" && method.Parameters.Count == 4)
        );
        MethodReference writeFixedValue = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteFixedValue" && method.HasGenericParameters && method.Parameters.Count == 3
            )
        );
        MethodReference writeFixedValueBoxed = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteFixedValueBoxed" && !method.HasGenericParameters && method.Parameters.Count == 4
            )
        );
        MethodReference writeFixedReference = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteFixedReference" && method.Parameters.Count == 2
            )
        );
        MethodReference isDetached = module.ImportReference(
            attachmentDefinition.Methods.Single(method =>
                method.Name == "get_IsDetached" && method.Parameters.Count == 0
            )
        );
        TypeDefinition runtimeDefinition = WeaveApi.ResolveEngineType(module, ReferenceRuntimeFullName, out _);
        MethodReference readFixedValue = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadFixedValue" && method.HasGenericParameters && method.Parameters.Count == 4
            )
        );
        MethodReference writeFixedRuntimeValue = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteFixedValue" && method.HasGenericParameters && method.Parameters.Count == 5
            )
        );
        MethodReference readFixedBoxed = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadFixedValueBoxed" && !method.HasGenericParameters && method.Parameters.Count == 5
            )
        );
        MethodReference writeFixedBoxed = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteFixedValueBoxed" && !method.HasGenericParameters && method.Parameters.Count == 6
            )
        );
        MethodReference readReference = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceField" && method.HasGenericParameters && method.Parameters.Count == 4
            )
        );
        MethodReference writeReference = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceField" && method.HasGenericParameters && method.Parameters.Count == 5
            )
        );
        MethodReference readDynamicString = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectDynamicString"
                && !method.HasGenericParameters
                && method.Parameters.Count == 3
            )
        );
        MethodReference writeDynamicString = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectDynamicString"
                && !method.HasGenericParameters
                && method.Parameters.Count == 4
            )
        );
        MethodReference readArrayLength = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectArrayLength"
                && method.HasGenericParameters
                && method.Parameters.Count == 6
            )
        );
        MethodReference readArrayElement = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectArrayElement"
                && method.HasGenericParameters
                && method.Parameters.Count == 7
            )
        );
        MethodReference writeArrayElement = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectArrayElement"
                && method.HasGenericParameters
                && method.Parameters.Count == 8
            )
        );
        MethodReference writeWholeArray = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteWholeReferenceObjectArray"
                && method.HasGenericParameters
                && method.Parameters.Count == 7
            )
        );
        MethodReference readReferenceAggregateArrayLength = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectReferenceAggregateArrayLength"
                && method.HasGenericParameters
                && method.Parameters.Count == 5
            )
        );
        MethodReference readReferenceAggregateArrayElement = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ReadReferenceObjectReferenceAggregateArrayElement"
                && method.HasGenericParameters
                && method.Parameters.Count == 6
            )
        );
        MethodReference writeReferenceAggregateArrayElement = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectReferenceAggregateArrayElement"
                && method.HasGenericParameters
                && method.Parameters.Count == 7
            )
        );
        MethodReference writeWholeReferenceAggregateArray = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteWholeReferenceObjectReferenceAggregateArray"
                && method.HasGenericParameters
                && method.Parameters.Count == 6
            )
        );
        MethodReference createListView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectListView"
                && method.HasGenericParameters
                && method.Parameters.Count == 7
            )
        );
        MethodReference createReferenceAggregateListView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectReferenceAggregateListView"
                && method.HasGenericParameters
                && method.Parameters.Count == 6
            )
        );
        MethodReference createDictionaryView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectDictionaryView"
                && method.HasGenericParameters
                && method.Parameters.Count == 10
            )
        );
        MethodReference createReferenceAggregateDictionaryValueView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectReferenceAggregateDictionaryValueView"
                && method.HasGenericParameters
                && method.Parameters.Count == 9
            )
        );
        MethodReference createSetView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectHashSetView"
                && method.HasGenericParameters
                && method.Parameters.Count == 7
            )
        );
        MethodReference createReferenceAggregateSetView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CreateReferenceObjectReferenceAggregateHashSetView"
                && method.HasGenericParameters
                && method.Parameters.Count == 6
            )
        );
        MethodReference writeListView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectListView"
                && method.HasGenericParameters
                && method.Parameters.Count == 4
            )
        );
        MethodReference writeDictionaryView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectDictionaryView"
                && method.HasGenericParameters
                && method.Parameters.Count == 4
            )
        );
        MethodReference writeSetView = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceObjectHashSetView"
                && method.HasGenericParameters
                && method.Parameters.Count == 4
            )
        );
        MethodReference getDetachedList = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "GetDetachedReferenceObjectList"
                && method.HasGenericParameters
                && method.Parameters.Count == 3
            )
        );
        MethodReference getDetachedDictionary = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "GetDetachedReferenceObjectDictionary"
                && method.HasGenericParameters
                && method.Parameters.Count == 3
            )
        );
        MethodReference getDetachedSet = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "GetDetachedReferenceObjectHashSet"
                && method.HasGenericParameters
                && method.Parameters.Count == 3
            )
        );
        MethodReference clearCollectionScratch = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "ClearReferenceObjectCollectionScratch"
                && !method.HasGenericParameters
                && method.Parameters.Count == 1
            )
        );
        MethodReference beginAggregateWrite = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "BeginReferenceObjectAggregateWrite"
                && !method.HasGenericParameters
                && method.Parameters.Count == 1
            )
        );
        MethodReference commitAggregateWrite = module.ImportReference(
            runtimeDefinition.Methods.Single(method =>
                method.Name == "CommitReferenceObjectAggregateWrite"
                && !method.HasGenericParameters
                && method.Parameters.Count == 2
            )
        );
        MethodReference writeDynamicList = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicList" && method.HasGenericParameters && method.Parameters.Count == 4
            )
        );
        MethodReference writeDynamicArray = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicArray" && method.HasGenericParameters && method.Parameters.Count == 4
            )
        );
        MethodReference writePayloadDynamicString = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicString" && !method.HasGenericParameters && method.Parameters.Count == 3
            )
        );
        MethodReference writeDynamicDictionary = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicDictionary" && method.HasGenericParameters && method.Parameters.Count == 5
            )
        );
        MethodReference writeDynamicSet = module.ImportReference(
            writerDefinition.Methods.Single(method =>
                method.Name == "WriteDynamicSet" && method.HasGenericParameters && method.Parameters.Count == 4
            )
        );
        TypeDefinition valueWriterDefinition = WeaveApi.ResolveEngineType(
            module,
            ManagedTypeNames.AcaciaReferenceValueWriter,
            out bool valueWriterLocal
        );
        TypeReference valueWriterType = valueWriterLocal
            ? valueWriterDefinition
            : module.ImportReference(valueWriterDefinition);
        MethodReference valueWriterWriteCollectionValue = module.ImportReference(
            valueWriterDefinition.Methods.Single(method =>
                method.Name == "WriteCollectionValue" && method.HasGenericParameters && method.Parameters.Count == 5
            )
        );
        MethodReference valueWriterWriteReferenceAggregateCollectionValue = module.ImportReference(
            valueWriterDefinition.Methods.Single(method =>
                method.Name == "WriteReferenceAggregateCollectionValue"
                && method.HasGenericParameters
                && method.Parameters.Count == 4
            )
        );

        MethodAttributes publicInterfaceMethod =
            MethodAttributes.Public
            | MethodAttributes.Final
            | MethodAttributes.Virtual
            | MethodAttributes.HideBySig
            | MethodAttributes.NewSlot;
        List<ReferenceAttachmentGroup> attachmentGroups = BuildReferenceAttachmentGroups(plans);
        foreach (ReferenceAttachmentGroup group in attachmentGroups)
        {
            var attachmentField = new FieldDefinition(
                ReferenceAttachmentFieldName,
                FieldAttributes.Family,
                attachmentType
            );
            group.Owner.Fields.Add(attachmentField);
            group.AttachmentField = attachmentField;
            group.Owner.Interfaces.Add(new InterfaceImplementation(interfaceType));
            foreach (ReferenceObjectWeavePlan plan in group.Plans)
                plan.AttachmentField = attachmentField;

            var getter = new MethodDefinition(
                "get_AcaciaReferenceAttachment",
                publicInterfaceMethod | MethodAttributes.SpecialName,
                attachmentType
            );
            getter.Overrides.Add(module.ImportReference(interfaceGetter));
            ILProcessor getterIl = getter.Body.GetILProcessor();
            getterIl.Emit(OpCodes.Ldarg_0);
            getterIl.Emit(OpCodes.Ldfld, attachmentField);
            getterIl.Emit(OpCodes.Ret);
            group.Owner.Methods.Add(getter);
            group.Owner.Properties.Add(
                new PropertyDefinition("AcaciaReferenceAttachment", PropertyAttributes.None, attachmentType)
                {
                    GetMethod = getter,
                }
            );

            MethodDefinition bind = CreateAttachmentMutationMethod(
                module,
                group.Owner,
                attachmentField,
                "BindAcaciaReference",
                bindAttachment,
                publicInterfaceMethod
            );
            bind.Overrides.Add(module.ImportReference(interfaceBind));
            MethodDefinition invalidate = CreateAttachmentMutationMethod(
                module,
                group.Owner,
                attachmentField,
                "InvalidateAcaciaReference",
                invalidateAttachment,
                publicInterfaceMethod
            );
            invalidate.Overrides.Add(module.ImportReference(interfaceInvalidate));
        }

        CreateReferencePhysicalMembers(
            module,
            api,
            plans,
            isDetached,
            readFixedValue,
            writeFixedRuntimeValue,
            readFixedBoxed,
            writeFixedBoxed,
            readReference,
            writeReference,
            readDynamicString,
            writeDynamicString,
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
            runtimeDefinition,
            beginAggregateWrite,
            commitAggregateWrite,
            writerType,
            writeFixedValue,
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

        foreach (ReferenceObjectWeavePlan plan in plans)
        {
            MethodDefinition capture = CreateReferenceCaptureMethod(
                module,
                plan,
                $"<Capture_{plan.Manifest.TypeId:X16}>k__AcaciaReferencePayload",
                writerType,
                beginPayload,
                writeFixedValue,
                writeFixedValueBoxed,
                writeFixedReference,
                writePayloadDynamicString,
                writeDynamicArray,
                getDetachedList,
                getDetachedDictionary,
                getDetachedSet,
                writeDynamicList,
                writeDynamicDictionary,
                writeDynamicSet,
                MethodAttributes.Assembly | MethodAttributes.HideBySig
            );
            MethodDefinition clear = CreateReferenceClearHelper(module, plan, clearCollectionScratch);
            ReferenceAttachmentGroup group = attachmentGroups.Single(candidate => candidate.Plans.Contains(plan));
            if (group.Plans.Count == 1)
            {
                capture.Name = "CaptureAcaciaReferencePayload";
                capture.Attributes = publicInterfaceMethod;
                capture.Overrides.Add(module.ImportReference(interfaceCapture));
                clear.Name = "ClearAcaciaReferenceScratch";
                clear.Attributes = publicInterfaceMethod;
                clear.Overrides.Add(module.ImportReference(interfaceClear));
            }
        }
        foreach (ReferenceAttachmentGroup group in attachmentGroups)
        {
            if (group.Plans.Count == 1)
                continue;
            MethodDefinition capture = CreateReferencePlanDispatcher(
                module,
                group,
                "CaptureAcaciaReferencePayload",
                writerType,
                publicInterfaceMethod,
                plan => plan.CapturePayload
            );
            capture.Overrides.Add(module.ImportReference(interfaceCapture));
            MethodDefinition clear = CreateReferencePlanDispatcher(
                module,
                group,
                "ClearAcaciaReferenceScratch",
                parameterType: null,
                publicInterfaceMethod,
                plan => plan.ClearScratch
            );
            clear.Overrides.Add(module.ImportReference(interfaceClear));
        }
    }
}
