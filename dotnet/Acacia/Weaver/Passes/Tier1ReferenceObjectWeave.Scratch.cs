using System.Collections.Generic;
using System.Linq;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void CreateReferenceScratchProperty(
        ModuleDefinition module,
        ReferenceObjectWeavePlan owner,
        ReferenceScratchFieldPlan fieldPlan,
        MethodReference isDetached,
        MethodReference readFixedValue,
        MethodReference writeFixedValue,
        MethodReference readReference,
        MethodReference writeReference)
    {
        WovenField woven = fieldPlan.Woven;
        FieldDefinition scratch = woven.Field;
        string propertyName = scratch.Name;
        scratch.Name = $"<{propertyName}>k__AcaciaReferenceScratch";
        scratch.Attributes |= FieldAttributes.NotSerialized;

        MethodAttributes visibility = AccessorVisibility(scratch);
        var getter = new MethodDefinition(
            "get_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            scratch.FieldType);
        ILProcessor getterIl = getter.Body.GetILProcessor();
        Instruction attachedRead = getterIl.Create(OpCodes.Nop);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldflda, owner.AttachmentField);
        getterIl.Emit(OpCodes.Call, isDetached);
        getterIl.Emit(OpCodes.Brfalse, attachedRead);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldfld, scratch);
        getterIl.Emit(OpCodes.Ret);
        getterIl.Append(attachedRead);
        getterIl.Emit(OpCodes.Ldarg_0);
        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldc_I4, woven.Offset);
            getterIl.Emit(OpCodes.Ldstr, woven.StorageName);
            var genericRead = new GenericInstanceMethod(readReference);
            genericRead.GenericArguments.Add(module.ImportReference(scratch.FieldType));
            getterIl.Emit(OpCodes.Call, genericRead);
        }
        else
        {
            getterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            getterIl.Emit(OpCodes.Ldc_I4, woven.Offset);
            getterIl.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
            var genericRead = new GenericInstanceMethod(readFixedValue);
            genericRead.GenericArguments.Add(module.ImportReference(scratch.FieldType));
            getterIl.Emit(OpCodes.Call, genericRead);
        }
        getterIl.Emit(OpCodes.Ret);
        owner.Type.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value",
            ParameterAttributes.None,
            scratch.FieldType));
        ILProcessor setterIl = setter.Body.GetILProcessor();
        Instruction attachedWrite = setterIl.Create(OpCodes.Nop);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldflda, owner.AttachmentField);
        setterIl.Emit(OpCodes.Call, isDetached);
        setterIl.Emit(OpCodes.Brfalse, attachedWrite);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Stfld, scratch);
        setterIl.Emit(OpCodes.Ret);
        setterIl.Append(attachedWrite);
        setterIl.Emit(OpCodes.Ldarg_0);
        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            setterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            setterIl.Emit(OpCodes.Ldc_I4, woven.Offset);
            setterIl.Emit(OpCodes.Ldstr, woven.StorageName);
            setterIl.Emit(OpCodes.Ldarg_1);
            var genericWrite = new GenericInstanceMethod(writeReference);
            genericWrite.GenericArguments.Add(module.ImportReference(scratch.FieldType));
            setterIl.Emit(OpCodes.Call, genericWrite);
        }
        else
        {
            setterIl.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            setterIl.Emit(OpCodes.Ldc_I4, woven.Offset);
            setterIl.Emit(OpCodes.Ldarg_1);
            setterIl.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
            var genericWrite = new GenericInstanceMethod(writeFixedValue);
            genericWrite.GenericArguments.Add(module.ImportReference(scratch.FieldType));
            setterIl.Emit(OpCodes.Call, genericWrite);
        }
        setterIl.Emit(OpCodes.Ret);
        owner.Type.Methods.Add(setter);

        var property = new PropertyDefinition(
            propertyName,
            PropertyAttributes.None,
            scratch.FieldType)
        {
            GetMethod = getter,
            SetMethod = setter,
        };
        foreach (CustomAttribute attribute in scratch.CustomAttributes)
        {
            property.CustomAttributes.Add(attribute);
        }
        scratch.CustomAttributes.Clear();
        owner.Type.Properties.Add(property);
        woven.Getter = getter;
        woven.Setter = setter;
    }

    private static void CreateReferenceScratchPropertyVariants(
        ModuleDefinition module,
        IReadOnlyList<(ReferenceObjectWeavePlan Plan, ReferenceScratchFieldPlan Field)> variants,
        MethodReference isDetached,
        MethodReference readFixedValue,
        MethodReference writeFixedValue,
        MethodReference readFixedBoxed,
        MethodReference writeFixedBoxed,
        MethodReference readReference,
        MethodReference writeReference)
    {
        (ReferenceObjectWeavePlan Plan, ReferenceScratchFieldPlan Field) first = variants[0];
        FieldDefinition scratch = first.Field.Woven.Field;
        TypeDefinition physicalOwner = scratch.DeclaringType;
        string propertyName = scratch.Name;
        RenameReferenceScratchField(
            module,
            scratch,
            $"<{propertyName}>k__AcaciaReferenceScratch");
        scratch.Attributes |= FieldAttributes.NotSerialized;
        MethodAttributes visibility = AccessorVisibility(scratch);
        bool needsDispatch = variants.Skip(1).Any(variant =>
            !ReferenceScratchLayoutsEquivalent(first.Field, variant.Field));

        var getter = new MethodDefinition(
            "get_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            scratch.FieldType);
        ILProcessor getterIl = getter.Body.GetILProcessor();
        Instruction attachedRead = getterIl.Create(OpCodes.Nop);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldflda, first.Plan.AttachmentField);
        getterIl.Emit(OpCodes.Call, isDetached);
        getterIl.Emit(OpCodes.Brfalse, attachedRead);
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldfld, scratch);
        getterIl.Emit(OpCodes.Ret);
        getterIl.Append(attachedRead);
        if (needsDispatch)
        {
            foreach ((ReferenceObjectWeavePlan plan, ReferenceScratchFieldPlan field) in variants)
            {
                Instruction next = getterIl.Create(OpCodes.Nop);
                EmitExactRuntimeTypeTest(module, getterIl, plan.ClosedType, next);
                EmitReferenceScratchRead(
                    module,
                    getterIl,
                    field,
                    readFixedValue,
                    readFixedBoxed,
                    readReference);
                getterIl.Emit(OpCodes.Ret);
                getterIl.Append(next);
            }
            EmitUnsupportedWovenLayout(module, getterIl, physicalOwner, "reference");
        }
        else
        {
            EmitReferenceScratchRead(
                module,
                getterIl,
                first.Field,
                readFixedValue,
                readFixedBoxed,
                readReference);
            getterIl.Emit(OpCodes.Ret);
        }
        physicalOwner.Methods.Add(getter);

        var setter = new MethodDefinition(
            "set_" + propertyName,
            visibility | MethodAttributes.SpecialName | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        setter.Parameters.Add(new ParameterDefinition(
            "value",
            ParameterAttributes.None,
            scratch.FieldType));
        ILProcessor setterIl = setter.Body.GetILProcessor();
        Instruction attachedWrite = setterIl.Create(OpCodes.Nop);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldflda, first.Plan.AttachmentField);
        setterIl.Emit(OpCodes.Call, isDetached);
        setterIl.Emit(OpCodes.Brfalse, attachedWrite);
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Stfld, scratch);
        setterIl.Emit(OpCodes.Ret);
        setterIl.Append(attachedWrite);
        if (needsDispatch)
        {
            foreach ((ReferenceObjectWeavePlan plan, ReferenceScratchFieldPlan field) in variants)
            {
                Instruction next = setterIl.Create(OpCodes.Nop);
                EmitExactRuntimeTypeTest(module, setterIl, plan.ClosedType, next);
                EmitReferenceScratchWrite(
                    module,
                    setterIl,
                    field,
                    writeFixedValue,
                    writeFixedBoxed,
                    writeReference);
                setterIl.Emit(OpCodes.Ret);
                setterIl.Append(next);
            }
            EmitUnsupportedWovenLayout(module, setterIl, physicalOwner, "reference");
        }
        else
        {
            EmitReferenceScratchWrite(
                module,
                setterIl,
                first.Field,
                writeFixedValue,
                writeFixedBoxed,
                writeReference);
            setterIl.Emit(OpCodes.Ret);
        }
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
        foreach ((ReferenceObjectWeavePlan _, ReferenceScratchFieldPlan field) in variants)
        {
            field.Woven.Getter = getter;
            field.Woven.Setter = setter;
        }
    }

    private static bool ReferenceScratchLayoutsEquivalent(
        ReferenceScratchFieldPlan left,
        ReferenceScratchFieldPlan right) =>
        left.Woven.Offset == right.Woven.Offset &&
        left.Woven.Size == right.Woven.Size &&
        left.Woven.Tag == right.Woven.Tag &&
        left.Woven.Kind == right.Woven.Kind &&
        string.Equals(left.Woven.StorageName, right.Woven.StorageName, StringComparison.Ordinal) &&
        string.Equals(
            CanonicalClosedCecilTypeName(left.EffectiveFieldType),
            CanonicalClosedCecilTypeName(right.EffectiveFieldType),
            StringComparison.Ordinal);

    private static void RenameReferenceScratchField(
        ModuleDefinition module,
        FieldDefinition field,
        string name)
    {
        List<FieldReference> references = module.GetTypes()
            .SelectMany(type => type.Methods)
            .Where(method => method.HasBody)
            .SelectMany(method => method.Body.Instructions)
            .Select(instruction => instruction.Operand)
            .OfType<FieldReference>()
            .Where(reference => ReferenceEquals(reference.Resolve(), field))
            .ToList();
        field.Name = name;
        foreach (FieldReference reference in references)
            reference.Name = name;
    }

    private static void EmitReferenceScratchRead(
        ModuleDefinition module,
        ILProcessor il,
        ReferenceScratchFieldPlan field,
        MethodReference readFixedValue,
        MethodReference readFixedBoxed,
        MethodReference readReference)
    {
        WovenField woven = field.Woven;
        TypeReference physicalType = woven.Field.FieldType;
        il.Emit(OpCodes.Ldarg_0);
        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            var genericRead = new GenericInstanceMethod(readReference);
            genericRead.GenericArguments.Add(
                ContainsOpenCecilType(physicalType)
                    ? module.TypeSystem.Object
                    : module.ImportReference(physicalType));
            il.Emit(OpCodes.Call, genericRead);
            if (ContainsOpenCecilType(physicalType))
                il.Emit(OpCodes.Unbox_Any, physicalType);
            return;
        }
        if (ContainsOpenCecilType(physicalType))
        {
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
            il.Emit(OpCodes.Ldtoken, field.EffectiveFieldType);
            il.Emit(OpCodes.Call, module.ImportReference(
                typeof(Type).GetMethod(
                    nameof(Type.GetTypeFromHandle),
                    new[] { typeof(RuntimeTypeHandle) })!));
            il.Emit(OpCodes.Call, readFixedBoxed);
            il.Emit(OpCodes.Unbox_Any, physicalType);
            return;
        }
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
        il.Emit(
            OpCodes.Call,
            GenericMethodOver(readFixedValue, module.ImportReference(physicalType)));
    }

    private static void EmitReferenceScratchWrite(
        ModuleDefinition module,
        ILProcessor il,
        ReferenceScratchFieldPlan field,
        MethodReference writeFixedValue,
        MethodReference writeFixedBoxed,
        MethodReference writeReference)
    {
        WovenField woven = field.Woven;
        TypeReference physicalType = woven.Field.FieldType;
        il.Emit(OpCodes.Ldarg_0);
        if (woven.Kind == FieldWeaveKind.SerializedReference)
        {
            il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
            il.Emit(OpCodes.Ldc_I4, woven.Offset);
            il.Emit(OpCodes.Ldstr, woven.StorageName);
            il.Emit(OpCodes.Ldarg_1);
            if (ContainsOpenCecilType(physicalType))
                il.Emit(OpCodes.Box, physicalType);
            var genericWrite = new GenericInstanceMethod(writeReference);
            genericWrite.GenericArguments.Add(
                ContainsOpenCecilType(physicalType)
                    ? module.TypeSystem.Object
                    : module.ImportReference(physicalType));
            il.Emit(OpCodes.Call, genericWrite);
            return;
        }
        il.Emit(OpCodes.Ldc_I4, checked((int)woven.FieldId));
        il.Emit(OpCodes.Ldc_I4, woven.Offset);
        il.Emit(OpCodes.Ldarg_1);
        if (ContainsOpenCecilType(physicalType))
        {
            il.Emit(OpCodes.Box, physicalType);
            il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
            il.Emit(OpCodes.Ldtoken, field.EffectiveFieldType);
            il.Emit(OpCodes.Call, module.ImportReference(
                typeof(Type).GetMethod(
                    nameof(Type.GetTypeFromHandle),
                    new[] { typeof(RuntimeTypeHandle) })!));
            il.Emit(OpCodes.Call, writeFixedBoxed);
            return;
        }
        il.Emit(OpCodes.Ldc_I4, (int)woven.Tag);
        il.Emit(
            OpCodes.Call,
            GenericMethodOver(writeFixedValue, module.ImportReference(physicalType)));
    }

}
