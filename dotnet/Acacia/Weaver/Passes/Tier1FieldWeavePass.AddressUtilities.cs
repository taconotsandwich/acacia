using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static bool CanCarryAggregateMutation(TypeReference type)
    {
        if (
            ScalarTagForType(type) is not null
            || type.FullName == StringFullName
            || type is GenericInstanceType asset && IsExactEngineType(asset.ElementType, AssetRefOpenTypeName)
            || type is GenericInstanceType nullable && nullable.ElementType.FullName == "System.Nullable`1"
            || InheritsFrom(type, NodeFullName)
            || InheritsFrom(type, ComponentFullName)
        )
        {
            return false;
        }
        if (type is ArrayType)
        {
            return true;
        }
        TypeDefinition? definition = SafeResolve(type);
        if (definition is null || definition.IsEnum)
        {
            return false;
        }
        return definition.IsSerializable
            || type is GenericInstanceType generic
                && generic.ElementType.FullName
                    is ListOpenTypeFullName
                        or DictionaryOpenTypeFullName
                        or HashSetOpenTypeFullName;
    }

    // A direct [Reference] slot holds the identity of a separately stored reference
    // object. A mutation through the loaded object lands in the referent's own
    // storage, never in the aggregate the address points into, so loading the slot
    // ends the aggregate's mutation region. A [Reference] collection is still owned
    // by the aggregate and keeps carrying mutations.
    private static bool IsReferenceIdentitySlot(FieldReference field)
    {
        if (
            field.FieldType is ArrayType
            || field.FieldType is GenericInstanceType collection
                && collection.ElementType.FullName
                    is ListOpenTypeFullName
                        or DictionaryOpenTypeFullName
                        or HashSetOpenTypeFullName
        )
        {
            return false;
        }
        FieldDefinition? definition;
        try
        {
            definition = field.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return false;
        }
        return definition?.CustomAttributes.Any(attribute =>
                IsExactEngineType(attribute.AttributeType, ManagedTypeNames.ReferenceAttribute)
            ) == true;
    }

    private static bool IsKnownNonMutatingAggregateCall(MethodReference method)
    {
        if (IsProvablyReadOnlyAggregateGetter(method))
        {
            return true;
        }
        string declaringType = method.DeclaringType is GenericInstanceType generic
            ? generic.ElementType.FullName
            : method.DeclaringType.FullName;
        if (declaringType is not (ListOpenTypeFullName or DictionaryOpenTypeFullName or HashSetOpenTypeFullName))
        {
            return false;
        }
        return method.Name.StartsWith("get_", System.StringComparison.Ordinal)
            || method.Name
                is "Contains"
                    or "ContainsKey"
                    or "TryGetValue"
                    or "GetValueOrDefault"
                    or "GetEnumerator"
                    or "CopyTo"
                    or "IndexOf";
    }

    private static bool IsProvablyReadOnlyAggregateGetter(MethodReference method)
    {
        if (!method.HasThis || !method.Name.StartsWith("get_", System.StringComparison.Ordinal))
        {
            return false;
        }
        if (AggregateCallReturnsMutationCarrier(method))
        {
            return false;
        }
        MethodDefinition? target;
        try
        {
            target = method.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return false;
        }
        if (target?.HasBody != true)
        {
            return false;
        }
        foreach (Instruction instruction in target.Body.Instructions)
        {
            if (
                instruction.OpCode.Code
                is Code.Stfld
                    or Code.Stsfld
                    or Code.Stobj
                    or Code.Initobj
                    or Code.Cpobj
                    or Code.Cpblk
                    or Code.Initblk
                    or Code.Stind_I
                    or Code.Stind_I1
                    or Code.Stind_I2
                    or Code.Stind_I4
                    or Code.Stind_I8
                    or Code.Stind_R4
                    or Code.Stind_R8
                    or Code.Stind_Ref
                    or Code.Call
                    or Code.Callvirt
                    or Code.Calli
                    or Code.Newobj
                    or Code.Throw
                    or Code.Rethrow
            )
            {
                return false;
            }
        }
        return true;
    }

    private static bool AggregateCallReturnsMutationCarrier(MethodReference method) =>
        AggregateReturnTypeIsMutationCarrier(CloseAggregateCallReturnType(method));

    private static bool AggregateReturnTypeIsMutationCarrier(TypeReference type)
    {
        if (type is ByReferenceType or PointerType || IsByRefLike(type))
        {
            return true;
        }
        if (
            type.FullName == "System.Void"
            || ScalarTagForType(type) is not null
            || type is GenericInstanceType asset && IsExactEngineType(asset.ElementType, AssetRefOpenTypeName)
            || InheritsFrom(type, NodeFullName)
            || InheritsFrom(type, ComponentFullName)
        )
        {
            return false;
        }
        if (
            type is GenericInstanceType nullable
            && nullable.ElementType.FullName == "System.Nullable`1"
            && nullable.GenericArguments.Count == 1
        )
        {
            return AggregateReturnTypeIsMutationCarrier(nullable.GenericArguments[0]);
        }
        return true;
    }

    private static TypeReference CloseAggregateCallReturnType(MethodReference method)
    {
        TypeReference returnType = method.ReturnType;
        if (method is GenericInstanceMethod genericMethod)
        {
            returnType = CloseAggregateMethodGenericType(returnType, genericMethod.GenericArguments, returnType.Module);
        }
        TypeDefinition? owner = SafeResolve(method.DeclaringType);
        if (owner is null || method.DeclaringType is not GenericInstanceType)
        {
            return returnType;
        }
        return CloseAggregateFieldType(returnType.Module, returnType, owner, method.DeclaringType);
    }

    private static TypeReference CloseAggregateMethodGenericType(
        TypeReference type,
        IList<TypeReference> arguments,
        ModuleDefinition module
    )
    {
        if (
            type is GenericParameter parameter
            && parameter.Type == GenericParameterType.Method
            && parameter.Position < arguments.Count
        )
        {
            return module.ImportReference(arguments[parameter.Position]);
        }
        if (type is ArrayType array)
        {
            return new ArrayType(CloseAggregateMethodGenericType(array.ElementType, arguments, module), array.Rank);
        }
        if (type is ByReferenceType byReference)
        {
            return new ByReferenceType(CloseAggregateMethodGenericType(byReference.ElementType, arguments, module));
        }
        if (type is PointerType pointer)
        {
            return new PointerType(CloseAggregateMethodGenericType(pointer.ElementType, arguments, module));
        }
        if (type is GenericInstanceType generic)
        {
            var result = new GenericInstanceType(module.ImportReference(generic.ElementType));
            foreach (TypeReference argument in generic.GenericArguments)
            {
                result.GenericArguments.Add(CloseAggregateMethodGenericType(argument, arguments, module));
            }
            return result;
        }
        return module.ImportReference(type);
    }

    private static bool AggregateCallConsumesTokenReceiver(MethodReference method, IReadOnlyList<AddressToken?> popped)
    {
        int receiverIndex = method.Parameters.Count;
        return method.HasThis && receiverIndex < popped.Count && popped[receiverIndex] is not null;
    }

    private static bool AggregateTokensAreValueArguments(MethodReference method, IReadOnlyList<AddressToken?> popped)
    {
        bool found = false;
        for (int parameterIndex = 0; parameterIndex < method.Parameters.Count; parameterIndex++)
        {
            int poppedIndex = method.Parameters.Count - 1 - parameterIndex;
            if (poppedIndex >= popped.Count || popped[poppedIndex] is null)
            {
                continue;
            }
            if (popped[poppedIndex] is AddressToken argument && !IsValueType(argument.ValueType))
            {
                return false;
            }
            if (method.Parameters[parameterIndex].ParameterType is ByReferenceType or PointerType)
            {
                return false;
            }
            found = true;
        }
        int receiverIndex = method.Parameters.Count;
        if (method.HasThis && receiverIndex < popped.Count && popped[receiverIndex] is not null)
        {
            return false;
        }
        return found;
    }

    private static string? AnalyzeReadonlyAddressCall(Instruction call, List<AddressToken?> popped)
    {
        if (call.Operand is not MethodReference called)
        {
            return "managed address is consumed by a call with no resolvable method operand";
        }

        string declaringName = called.DeclaringType.FullName;
        if (declaringName == "System.Threading.Interlocked")
        {
            return $"atomic operation '{called.FullName}' cannot be preserved across native ECS storage";
        }
        if (declaringName == "System.Threading.Volatile")
        {
            return $"volatile operation '{called.FullName}' cannot be preserved across native ECS storage";
        }
        if (
            declaringName
            is "System.Runtime.CompilerServices.Unsafe"
                or "System.Runtime.InteropServices.MemoryMarshal"
                or CollectionsMarshalFullName
        )
        {
            return $"unsafe ref operation '{called.FullName}' would expose native ECS storage";
        }
        if (called.ReturnType is ByReferenceType or PointerType || IsByRefLike(called.ReturnType))
        {
            return $"call '{called.FullName}' returns a value that can carry the managed address";
        }

        int parameterCount = called.Parameters.Count;
        for (int parameterIndex = 0; parameterIndex < parameterCount; parameterIndex++)
        {
            int poppedIndex = parameterCount - 1 - parameterIndex;
            if (poppedIndex < popped.Count && popped[poppedIndex] is not null)
            {
                return $"managed address is passed as ref/out/in parameter {parameterIndex + 1} "
                    + $"to '{called.FullName}'";
            }
        }

        int receiverIndex = parameterCount;
        AddressToken? receiver = called.HasThis && receiverIndex < popped.Count ? popped[receiverIndex] : null;
        for (int i = 0; i < popped.Count; i++)
        {
            if (popped[i] is not null && i != receiverIndex)
            {
                return $"call '{called.FullName}' consumes the managed address in an unproven position";
            }
        }
        if (receiver is null)
        {
            return $"call '{called.FullName}' does not use the managed address as a readonly value receiver";
        }

        MethodDefinition? target = ResolveReadonlyCallTarget(called, receiver.ValueType);
        if (target is null || !HasIsReadOnlyAttribute(target) && !HasIsReadOnlyAttribute(target.DeclaringType))
        {
            return $"mutable instance call '{called.FullName}' has no provable leaf write set; "
                + "copy the whole value to a local, mutate it, then assign it back";
        }

        return null;
    }

    private static MethodDefinition? ResolveReadonlyCallTarget(MethodReference called, TypeReference receiverType)
    {
        MethodReference signature = called is GenericInstanceMethod generic ? generic.ElementMethod : called;

        try
        {
            MethodDefinition? resolved = called.Resolve();
            if (resolved is not null && MethodSignatureMatches(resolved, signature))
            {
                return resolved;
            }
        }
        catch (AssemblyResolutionException) { }

        TypeDefinition? receiver = SafeResolve(receiverType);
        if (receiver is not null)
        {
            MethodDefinition? concrete = receiver.Methods.FirstOrDefault(candidate =>
                MethodSignatureMatches(candidate, signature)
            );
            if (concrete is not null)
            {
                return concrete;
            }
        }

        return null;
    }

    private static bool MethodSignatureMatches(MethodDefinition candidate, MethodReference signature)
    {
        return candidate.Name == signature.Name
            && candidate.HasThis == signature.HasThis
            && candidate.GenericParameters.Count == signature.GenericParameters.Count
            && candidate.Parameters.Count == signature.Parameters.Count
            && SignatureShape(candidate.ReturnType, candidate.DeclaringType)
                == SignatureShape(signature.ReturnType, signature.DeclaringType)
            && candidate
                .Parameters.Select(parameter => SignatureShape(parameter.ParameterType, candidate.DeclaringType))
                .SequenceEqual(
                    signature.Parameters.Select(parameter =>
                        SignatureShape(parameter.ParameterType, signature.DeclaringType)
                    ),
                    System.StringComparer.Ordinal
                );
    }

    private static bool HasIsReadOnlyAttribute(ICustomAttributeProvider provider) =>
        provider.HasCustomAttributes
        && provider.CustomAttributes.Any(attribute =>
            attribute.AttributeType.FullName == "System.Runtime.CompilerServices.IsReadOnlyAttribute"
        );

    private static bool IsByRefLike(TypeReference type)
    {
        TypeDefinition? definition = SafeResolve(type);
        return definition is not null
            && definition.HasCustomAttributes
            && definition.CustomAttributes.Any(attribute =>
                attribute.AttributeType.FullName == "System.Runtime.CompilerServices.IsByRefLikeAttribute"
            );
    }

    private static bool IsValueType(TypeReference type) => type.IsValueType || SafeResolve(type)?.IsValueType == true;

    private static bool HasVolatileModifier(TypeReference type)
    {
        for (
            TypeReference? current = type;
            current is TypeSpecification specification;
            current = specification.ElementType
        )
        {
            if (
                current is RequiredModifierType required
                && required.ModifierType.FullName == "System.Runtime.CompilerServices.IsVolatile"
            )
            {
                return true;
            }
        }
        return false;
    }

    private static string? AddressPrefixError(Instruction instruction)
    {
        foreach (Instruction prefix in PrefixChain(instruction))
        {
            string? error = prefix.OpCode.Code switch
            {
                Code.Volatile => "volatile prefix cannot be preserved by ECS read/modify/write lowering",
                Code.Unaligned =>
                    "unaligned managed-address access cannot be preserved by ECS read/modify/write lowering",
                Code.Tail => "tail call cannot carry an ECS-backed managed address",
                Code.Readonly => "readonly managed-address prefix is not valid for a writable ECS scratch value",
                Code.No => "no-check prefix cannot be preserved by ECS read/modify/write lowering",
                _ => null,
            };
            if (error is not null)
            {
                return error;
            }
        }
        return null;
    }

    private static string? RootPrefixError(Instruction instruction, bool allowReadonly)
    {
        foreach (Instruction prefix in PrefixChain(instruction))
        {
            if (allowReadonly && prefix.OpCode == OpCodes.Readonly)
            {
                continue;
            }

            return prefix.OpCode.Code switch
            {
                Code.Volatile => "volatile prefix on a rewritten ECS address root cannot be preserved",
                Code.Unaligned => "unaligned prefix on a rewritten ECS address root cannot be preserved",
                Code.Readonly => "readonly prefix is not valid on this rewritten ECS address root",
                Code.No => "no-check prefix on ldelema cannot be preserved by ECS bounds checks",
                _ => $"prefix '{prefix.OpCode.Name}' on a rewritten ECS address root is unsupported",
            };
        }
        return null;
    }

    private static List<Instruction> PrefixChain(Instruction instruction)
    {
        var prefixes = new List<Instruction>();
        for (
            Instruction? current = instruction.Previous;
            current is not null && current.OpCode.OpCodeType == OpCodeType.Prefix;
            current = current.Previous
        )
        {
            prefixes.Add(current);
        }
        prefixes.Reverse();
        return prefixes;
    }

    private static string? FindArrayIdentityHazard(
        MethodDefinition method,
        Instruction root,
        Instruction sink,
        FieldDefinition arrayField
    )
    {
        var visited = new HashSet<MethodDefinition>();
        for (Instruction? current = root.Next; current is not null; current = current.Next)
        {
            if (IsStoreToField(current, arrayField))
            {
                return $"the address region replaces array field '{arrayField.FullName}' after "
                    + "capturing it; native ECS storage cannot represent the old array identity";
            }

            if (current.OpCode.Code == Code.Calli)
            {
                return "an indirect call may replace the captured array before address writeback";
            }

            if (current.OpCode.Code is Code.Call or Code.Callvirt && current.Operand is MethodReference called)
            {
                MethodDefinition? target = TryResolveMethod(called);
                if (target is null)
                {
                    return $"unresolved call '{called.FullName}' may replace the captured array "
                        + "before address writeback";
                }
                if (target.IsVirtual && !target.IsFinal && !target.DeclaringType.IsSealed)
                {
                    return $"virtual call '{called.FullName}' may replace the captured array "
                        + "before address writeback";
                }

                if (target.Module != method.Module)
                {
                    return $"unproven external call '{called.FullName}' may replace array field "
                        + $"'{arrayField.FullName}' after it was captured";
                }

                if (MethodCanReplaceArrayField(target, arrayField, visited))
                {
                    return $"call '{called.FullName}' may replace array field "
                        + $"'{arrayField.FullName}' after it was captured";
                }
            }

            if (current == sink)
            {
                break;
            }
        }
        return null;
    }

    private static bool MethodCanReplaceArrayField(
        MethodDefinition method,
        FieldDefinition arrayField,
        HashSet<MethodDefinition> visited
    )
    {
        if (!method.HasBody)
        {
            return true;
        }
        if (!visited.Add(method))
        {
            return false;
        }

        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (IsStoreToField(instruction, arrayField))
            {
                return true;
            }

            if (instruction.OpCode.Code == Code.Calli)
            {
                return true;
            }

            if (
                instruction.OpCode.Code is not (Code.Call or Code.Callvirt)
                || instruction.Operand is not MethodReference called
            )
            {
                continue;
            }

            MethodDefinition? target = TryResolveMethod(called);
            if (target is null)
            {
                return true;
            }
            if (target.IsVirtual && !target.IsFinal && !target.DeclaringType.IsSealed)
            {
                return true;
            }
            if (target.Module != method.Module)
            {
                return true;
            }
            if (MethodCanReplaceArrayField(target, arrayField, visited))
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsStoreToField(Instruction instruction, FieldDefinition expected)
    {
        if (instruction.OpCode != OpCodes.Stfld || instruction.Operand is not FieldReference field)
        {
            return false;
        }

        try
        {
            return field.Resolve() == expected || field.FullName == expected.FullName;
        }
        catch (AssemblyResolutionException)
        {
            return field.FullName == expected.FullName;
        }
    }

    private static MethodDefinition? TryResolveMethod(MethodReference method)
    {
        try
        {
            return method.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }

    private static void PushUnknown(List<AddressToken?> stack, int count)
    {
        for (int i = 0; i < count; i++)
        {
            stack.Add(null);
        }
    }

    private static string ManagedAddressDiagnostic(
        TypeDefinition declaringType,
        FieldDefinition field,
        MethodDefinition method,
        Instruction at,
        string reason
    ) =>
        $"  cannot weave managed-address use rooted at ldflda/ldelema for "
        + $"'{declaringType.FullName}.{field.Name}' in '{method.FullName}' at IL_{at.Offset:x4}: "
        + $"{reason}";

    private static void ThrowManagedAddressDiagnostics(List<string> diagnostics)
    {
        if (diagnostics.Count == 0)
        {
            return;
        }

        throw new WeaverException(
            "a managed address into an ECS-backed serialized field cannot be woven safely. Acacia "
                + "supports only a non-escaping leaf read/modify/write within one basic block. Copy the value "
                + "to a local, mutate it, then assign it back. Sites:\n"
                + string.Join("\n", diagnostics)
        );
    }
}
