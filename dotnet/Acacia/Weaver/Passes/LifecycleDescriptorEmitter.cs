using System;
using System.Collections.Generic;
using System.Linq;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

internal static class LifecycleDescriptorEmitter
{
    private const string RuntimeTypeName = ManagedTypeNames.ScriptRuntime;
    private const string RegistrationMethodName = "SetScriptLifecycleDescriptor";

    internal static bool Emit(
        ModuleDefinition module,
        IReadOnlyList<LifecycleDescriptor> descriptors)
    {
        IReadOnlyList<MethodDefinition> targets = FindRegistrationTargets(module);
        if (targets.Count == 0 || descriptors.Count == 0)
            return false;

        MethodReference registration = ResolveRegistrationMethod(module);
        bool changed = false;
        foreach (MethodDefinition target in targets)
        {
            if (CallsRegistration(target))
                continue;
            EmitInto(target, registration, descriptors);
            changed = true;
        }
        return changed;
    }

    private static IReadOnlyList<MethodDefinition> FindRegistrationTargets(
        ModuleDefinition module)
    {
        TypeDefinition? generated = module.GetType(ManagedTypeNames.ScriptRegistration);
        MethodDefinition? registerAll = generated?.Methods.SingleOrDefault(method =>
            method.Name == "RegisterAll" &&
            method.IsStatic &&
            method.Parameters.Count == 0 &&
            method.ReturnType.MetadataType == MetadataType.Void);
        if (registerAll is not null)
            return new[] { registerAll };

        return module.GetTypes()
            .Where(type =>
                type.Name == ImportFacadeNaming.TypeName &&
                type.Namespace.StartsWith(
                    ImportFacadeNaming.RootNamespace + ".",
                    StringComparison.Ordinal))
            .SelectMany(type => type.Methods)
            .Where(method =>
                method.Name == "RegisterScriptsForNativeHost" &&
                method.IsStatic &&
                method.Parameters.Count == 0 &&
                method.ReturnType.MetadataType == MetadataType.Void)
            .ToArray();
    }

    private static void EmitInto(
        MethodDefinition target,
        MethodReference registration,
        IReadOnlyList<LifecycleDescriptor> descriptors)
    {
        if (!target.HasBody)
            throw new WeaverException($"registration method '{target.FullName}' has no IL body.");

        Instruction[] returns = target.Body.Instructions
            .Where(instruction => instruction.OpCode.Code == Code.Ret)
            .ToArray();
        if (returns.Length != 1)
        {
            throw new WeaverException(
                $"registration method '{target.FullName}' must have one return before lifecycle " +
                "descriptors can be appended safely.");
        }

        ILProcessor il = target.Body.GetILProcessor();
        Instruction before = returns[0];
        foreach (LifecycleDescriptor descriptor in descriptors)
        {
            Insert(il, before, OpCodes.Ldc_I8, unchecked((long)descriptor.TypeId));
            Insert(il, before, OpCodes.Ldc_I4, (int)descriptor.CallbackBit);
            Insert(il, before, OpCodes.Ldc_I4, (int)descriptor.AccessMode);
            EmitEmptyKeys(il, before, target.Module.TypeSystem.UInt64);
            if (descriptor.AccessMode == LifecycleAccessMode.Declared)
            {
                EmitManagedStateWrites(
                    il,
                    before,
                    descriptor.ManagedStateTypeIds,
                    target.Module.TypeSystem.UInt64);
            }
            else
                EmitEmptyKeys(il, before, target.Module.TypeSystem.UInt64);
            Insert(il, before, OpCodes.Call, registration);
        }
        target.Body.MaxStackSize = Math.Max(target.Body.MaxStackSize, 5);
    }

    private static void EmitEmptyKeys(
        ILProcessor il,
        Instruction before,
        TypeReference uint64)
    {
        Insert(il, before, OpCodes.Ldc_I4_0);
        Insert(il, before, OpCodes.Newarr, uint64);
    }

    private static void EmitManagedStateWrites(
        ILProcessor il,
        Instruction before,
        IReadOnlyList<ulong> typeIds,
        TypeReference uint64)
    {
        Insert(il, before, OpCodes.Ldc_I4, checked(typeIds.Count * 2));
        Insert(il, before, OpCodes.Newarr, uint64);
        for (int index = 0; index < typeIds.Count; index++)
        {
            EmitArrayElement(
                il,
                before,
                index * 2,
                LifecycleDescriptorModel.ManagedScriptStateDomain);
            EmitArrayElement(il, before, index * 2 + 1, typeIds[index]);
        }
    }

    private static void EmitArrayElement(
        ILProcessor il,
        Instruction before,
        int index,
        ulong value)
    {
        Insert(il, before, OpCodes.Dup);
        Insert(il, before, OpCodes.Ldc_I4, index);
        Insert(il, before, OpCodes.Ldc_I8, unchecked((long)value));
        Insert(il, before, OpCodes.Stelem_I8);
    }

    private static MethodReference ResolveRegistrationMethod(ModuleDefinition module)
    {
        TypeDefinition runtime = ResolveRuntimeType(module);
        MethodDefinition method = runtime.Methods.SingleOrDefault(candidate =>
            candidate.Name == RegistrationMethodName &&
            candidate.IsStatic &&
            candidate.Parameters.Count == 5 &&
            candidate.Parameters[0].ParameterType.MetadataType == MetadataType.UInt64 &&
            candidate.Parameters[1].ParameterType.MetadataType == MetadataType.UInt16 &&
            candidate.Parameters[2].ParameterType.MetadataType == MetadataType.Byte &&
            IsUInt64Array(candidate.Parameters[3].ParameterType) &&
            IsUInt64Array(candidate.Parameters[4].ParameterType))
            ?? throw new WeaverException(
                $"'{runtime.Module.Assembly.Name.Name}' has no current " +
                $"{RuntimeTypeName}.{RegistrationMethodName} registration method.");
        return module.ImportReference(method);
    }

    private static TypeDefinition ResolveRuntimeType(ModuleDefinition module)
    {
        TypeDefinition? local = module.GetType(RuntimeTypeName);
        if (local is not null)
            return local;

        AssemblyNameReference engine = module.AssemblyReferences
            .FirstOrDefault(reference => reference.Name == "Acacia.Engine")
            ?? throw new WeaverException(
                $"assembly '{module.Assembly.Name.Name}' does not reference Acacia.Engine.");
        try
        {
            return module.AssemblyResolver.Resolve(engine).MainModule.GetType(RuntimeTypeName)
                ?? throw new WeaverException(
                    $"the referenced Acacia.Engine does not define {RuntimeTypeName}.");
        }
        catch (AssemblyResolutionException ex)
        {
            throw new WeaverException(
                "could not resolve Acacia.Engine while emitting lifecycle descriptors.",
                ex);
        }
    }

    private static bool CallsRegistration(MethodDefinition method) =>
        method.HasBody && method.Body.Instructions.Any(instruction =>
            instruction.Operand is MethodReference called &&
            called.Name == RegistrationMethodName &&
            called.DeclaringType.FullName == RuntimeTypeName);

    private static bool IsUInt64Array(TypeReference type) =>
        type is ArrayType array &&
        array.Rank == 1 &&
        array.ElementType.MetadataType == MetadataType.UInt64;

    private static void Insert(ILProcessor il, Instruction before, OpCode opCode) =>
        il.InsertBefore(before, Instruction.Create(opCode));

    private static void Insert(
        ILProcessor il,
        Instruction before,
        OpCode opCode,
        int operand) =>
        il.InsertBefore(before, Instruction.Create(opCode, operand));

    private static void Insert(
        ILProcessor il,
        Instruction before,
        OpCode opCode,
        long operand) =>
        il.InsertBefore(before, Instruction.Create(opCode, operand));

    private static void Insert(
        ILProcessor il,
        Instruction before,
        OpCode opCode,
        TypeReference operand) =>
        il.InsertBefore(before, Instruction.Create(opCode, operand));

    private static void Insert(
        ILProcessor il,
        Instruction before,
        OpCode opCode,
        MethodReference operand) =>
        il.InsertBefore(before, Instruction.Create(opCode, operand));
}
