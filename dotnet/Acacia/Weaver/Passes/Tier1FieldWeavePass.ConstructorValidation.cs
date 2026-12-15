using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void ValidateConstructorFieldStores(
        List<MethodDefinition> methods,
        IEnumerable<WovenField> scalarFields,
        IEnumerable<WovenArrayField> arrayFields,
        IEnumerable<WovenListField> listFields,
        IEnumerable<WovenDictionaryField> dictionaryFields,
        IEnumerable<WovenSetField> setFields,
        IEnumerable<WovenAggregateField> aggregateFields
    )
    {
        var policies = new Dictionary<FieldDefinition, bool>();
        foreach (WovenField field in scalarFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenArrayField field in arrayFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenListField field in listFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenDictionaryField field in dictionaryFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenSetField field in setFields)
        {
            policies[field.Field] = field.HasInitializer;
        }
        foreach (WovenAggregateField field in aggregateFields)
        {
            policies[field.Field] =
                field.Manifest.MemberPath.Count > 0
                && field.Leaves.Any(leaf =>
                    leaf.FixedField?.HasInitializer == true || leaf.DynamicField?.HasInitializer == true
                );
        }

        var violations = new List<string>();
        foreach (MethodDefinition method in methods.Where(m => m.IsConstructor && !m.IsStatic))
        {
            if (!policies.Keys.Any(field => IsSameOrBaseType(field.DeclaringType, method.DeclaringType)))
            {
                continue;
            }
            var constructorState = new ConstructorHelperState(method, true, false);
            ValidateConstructorPolymorphicCalls(constructorState, method.DeclaringType, violations);
            int constructorCallIndex = method
                .Body.Instructions.Select((instruction, index) => (instruction, index))
                .Where(item =>
                    item.instruction.OpCode == OpCodes.Call
                    && item.instruction.Operand is MethodReference reference
                    && reference.Name == ".ctor"
                )
                .Select(item => item.index)
                .DefaultIfEmpty(-1)
                .First();
            bool delegatesToSameType = method.Body.Instructions.Any(instruction =>
                (instruction.OpCode == OpCodes.Call || instruction.OpCode == OpCodes.Callvirt)
                && instruction.Operand is MethodReference reference
                && reference.Name == ".ctor"
                && reference.DeclaringType.FullName == method.DeclaringType.FullName
            );
            var counts = new Dictionary<FieldDefinition, int>();
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.Operand is not FieldReference reference)
                {
                    continue;
                }

                FieldDefinition? definition = reference.Resolve();
                if (definition is null || !policies.ContainsKey(definition))
                {
                    continue;
                }
                ReceiverKind receiver = GetFieldReceiverKind(method, instruction);
                if (receiver == ReceiverKind.OtherArgument)
                {
                    continue;
                }
                if (receiver == ReceiverKind.Unknown)
                {
                    violations.Add(
                        $"  {definition.DeclaringType.FullName}.{definition.Name} has an unproven receiver "
                            + $"in {method.FullName}; constructor access is only safe on a known other instance"
                    );
                    continue;
                }

                if (definition.DeclaringType != method.DeclaringType)
                {
                    if (IsSameOrBaseType(definition.DeclaringType, method.DeclaringType))
                    {
                        violations.Add(
                            $"  inherited woven field {definition.DeclaringType.FullName}.{definition.Name} "
                                + $"accessed through this in {method.FullName} before native field storage is attached"
                        );
                    }
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld || instruction.OpCode == OpCodes.Ldflda)
                {
                    violations.Add(
                        $"  {definition.DeclaringType.FullName}.{definition.Name} read in "
                            + $"{method.FullName} before native field storage is attached"
                    );
                    continue;
                }
                if (instruction.OpCode != OpCodes.Stfld)
                {
                    continue;
                }

                if (method.Body.Instructions.IndexOf(instruction) > constructorCallIndex)
                {
                    violations.Add(
                        $"  {definition.DeclaringType.FullName}.{definition.Name} is stored after the "
                            + $"constructor-chain call in {method.FullName}; it is an explicit constructor-body write"
                    );
                    continue;
                }

                counts.TryGetValue(definition, out int count);
                counts[definition] = count + 1;
            }

            foreach ((FieldDefinition field, int count) in counts)
            {
                bool hasInitializer = policies[field];
                if (delegatesToSameType || !hasInitializer || count > 1)
                {
                    violations.Add(
                        $"  {field.DeclaringType.FullName}.{field.Name} written {count} time(s) in "
                            + $"{method.FullName}; manifest hasInitializer="
                            + $"{hasInitializer.ToString().ToLowerInvariant()}"
                    );
                }
            }

            foreach (ConstructorHelperState helperState in ReachableConstructorHelpers(method))
            {
                MethodDefinition helper = helperState.Method;
                ValidateConstructorPolymorphicCalls(helperState, method.DeclaringType, violations);
                foreach (Instruction instruction in helper.Body.Instructions)
                {
                    if (
                        instruction.Operand is not FieldReference reference
                        || (
                            instruction.OpCode != OpCodes.Ldfld
                            && instruction.OpCode != OpCodes.Stfld
                            && instruction.OpCode != OpCodes.Ldflda
                        )
                    )
                    {
                        continue;
                    }

                    FieldDefinition? field = reference.Resolve();
                    if (
                        field is null
                        || !policies.ContainsKey(field)
                        || !IsSameOrBaseType(field.DeclaringType, method.DeclaringType)
                        || !ReceiverMayAliasConstructorThis(helperState, GetFieldReceiverKind(helper, instruction))
                    )
                    {
                        continue;
                    }

                    violations.Add(
                        $"  {field.DeclaringType.FullName}.{field.Name} accessed by {helper.FullName}, "
                            + $"which is called from {method.FullName} before native field storage is attached"
                    );
                }
            }
        }

        if (violations.Count > 0)
        {
            throw new WeaverException(
                "a constructor writes a woven serialized field outside its declaration initializer. "
                    + "Move the value to the field declaration so Acacia can bake it into native defaults, "
                    + "or perform the assignment from a lifecycle callback after the script is attached. Sites:\n"
                    + string.Join("\n", violations)
            );
        }
    }

    private static void ValidateConstructorPolymorphicCalls(
        ConstructorHelperState state,
        TypeDefinition scriptType,
        List<string> violations
    )
    {
        foreach (Instruction instruction in state.Method.Body.Instructions)
        {
            if (
                instruction.OpCode != OpCodes.Callvirt
                || instruction.Operand is not MethodReference reference
                || !ReceiverMayAliasConstructorThis(state, GetCallReceiverKind(state.Method, instruction, reference))
            )
            {
                continue;
            }

            MethodDefinition? target;
            TypeDefinition? declaringType;
            try
            {
                target = reference.Resolve();
                declaringType = reference.DeclaringType.Resolve();
            }
            catch (AssemblyResolutionException)
            {
                target = null;
                declaringType = null;
            }

            bool virtualScriptCall =
                target is not null && target.IsVirtual && IsSameOrBaseType(target.DeclaringType, scriptType);
            bool interfaceDispatch = declaringType?.IsInterface == true;
            if (!virtualScriptCall && !interfaceDispatch)
            {
                continue;
            }

            violations.Add(
                $"  polymorphic script call {reference.FullName} from {state.Method.FullName} "
                    + "can dispatch through the constructing instance before native field storage is attached"
            );
        }
    }

    private static IEnumerable<ConstructorHelperState> ReachableConstructorHelpers(MethodDefinition constructor)
    {
        var reached = new Dictionary<MethodDefinition, (bool ThisAlias, bool ArgumentAlias)>();
        var pending = new Stack<ConstructorHelperState>();
        pending.Push(new ConstructorHelperState(constructor, true, false));

        while (pending.Count > 0)
        {
            ConstructorHelperState currentState = pending.Pop();
            MethodDefinition current = currentState.Method;
            foreach (Instruction instruction in current.Body.Instructions)
            {
                bool isDelegateTarget =
                    (instruction.OpCode == OpCodes.Ldftn || instruction.OpCode == OpCodes.Ldvirtftn)
                    && IsImmediatelyInvokedDelegateTarget(instruction);
                if (
                    (!isDelegateTarget && instruction.OpCode != OpCodes.Call && instruction.OpCode != OpCodes.Callvirt)
                    || instruction.Operand is not MethodReference reference
                )
                {
                    continue;
                }

                MethodDefinition? target;
                try
                {
                    target = reference.Resolve();
                }
                catch (AssemblyResolutionException)
                {
                    continue;
                }

                if (target is null || !target.HasBody || target.IsConstructor || target.Module != constructor.Module)
                {
                    continue;
                }

                bool thisAlias;
                bool argumentAlias;
                if (isDelegateTarget)
                {
                    thisAlias =
                        target.HasThis
                        && ReceiverMayAliasConstructorThis(currentState, GetReceiverKind(current, instruction, 1));
                    argumentAlias = IsCompilerGeneratedClosure(target);
                }
                else
                {
                    bool targetUsesScriptReceiver =
                        reference.HasThis && IsSameOrBaseType(target.DeclaringType, constructor.DeclaringType);
                    thisAlias =
                        targetUsesScriptReceiver
                        && ReceiverMayAliasConstructorThis(
                            currentState,
                            GetCallReceiverKind(current, instruction, reference)
                        );
                    argumentAlias = CallArgumentsMayAliasConstructorThis(currentState, instruction, reference);
                }

                if (!thisAlias && !argumentAlias)
                {
                    continue;
                }

                reached.TryGetValue(target, out var prior);
                bool combinedThisAlias = prior.ThisAlias || thisAlias;
                bool combinedArgumentAlias = prior.ArgumentAlias || argumentAlias;
                if (combinedThisAlias == prior.ThisAlias && combinedArgumentAlias == prior.ArgumentAlias)
                {
                    continue;
                }

                reached[target] = (combinedThisAlias, combinedArgumentAlias);
                var next = new ConstructorHelperState(target, combinedThisAlias, combinedArgumentAlias);
                pending.Push(next);
                yield return next;
            }
        }
    }

    private static bool CallArgumentsMayAliasConstructorThis(
        ConstructorHelperState state,
        Instruction callInstruction,
        MethodReference calledMethod
    )
    {
        for (int i = 0; i < calledMethod.Parameters.Count; i++)
        {
            int required = calledMethod.Parameters.Count - i;
            if (ReceiverMayAliasConstructorThis(state, GetReceiverKind(state.Method, callInstruction, required)))
            {
                return true;
            }
        }
        return false;
    }

    private static bool ReceiverMayAliasConstructorThis(ConstructorHelperState state, ReceiverKind receiver) =>
        receiver switch
        {
            ReceiverKind.This => state.ThisIsConstructorThis,
            ReceiverKind.OtherArgument => state.ArgumentsMayContainConstructorThis,
            ReceiverKind.Unknown => state.ThisIsConstructorThis || state.ArgumentsMayContainConstructorThis,
            _ => false,
        };

    private static bool IsCompilerGeneratedClosure(MethodDefinition method) =>
        method.Name.Contains("b__", StringComparison.Ordinal) || method.Name.Contains("g__", StringComparison.Ordinal);

    private sealed record ConstructorHelperState(
        MethodDefinition Method,
        bool ThisIsConstructorThis,
        bool ArgumentsMayContainConstructorThis
    );

    private static bool IsImmediatelyInvokedDelegateTarget(Instruction loadFunction)
    {
        for (Instruction? current = loadFunction.Next; current is not null; current = current.Next)
        {
            if (
                (current.OpCode == OpCodes.Call || current.OpCode == OpCodes.Callvirt)
                && current.Operand is MethodReference reference
                && reference.Name == "Invoke"
            )
            {
                return true;
            }
            if (
                current.OpCode == OpCodes.Stfld
                || current.OpCode == OpCodes.Stsfld
                || current.OpCode.Code
                    is Code.Stloc
                        or Code.Stloc_0
                        or Code.Stloc_1
                        or Code.Stloc_2
                        or Code.Stloc_3
                        or Code.Stloc_S
                || IsFlowBreak(current.OpCode)
            )
            {
                return false;
            }
        }
        return false;
    }

    private static bool IsSameOrBaseType(TypeDefinition candidate, TypeDefinition type)
    {
        for (TypeDefinition? current = type; current is not null; )
        {
            if (current == candidate)
            {
                return true;
            }

            try
            {
                current = current.BaseType?.Resolve();
            }
            catch (AssemblyResolutionException)
            {
                return false;
            }
        }
        return false;
    }

    private enum ReceiverKind
    {
        This,
        OtherArgument,
        Unknown,
    }

    private static bool IsThisFieldReceiver(MethodDefinition method, Instruction fieldInstruction) =>
        GetFieldReceiverKind(method, fieldInstruction) == ReceiverKind.This;

    private static ReceiverKind GetFieldReceiverKind(MethodDefinition method, Instruction fieldInstruction)
    {
        int required = fieldInstruction.OpCode == OpCodes.Stfld ? 2 : 1;
        return GetReceiverKind(method, fieldInstruction, required);
    }

    private static ReceiverKind GetCallReceiverKind(
        MethodDefinition method,
        Instruction callInstruction,
        MethodReference calledMethod
    )
    {
        if (!calledMethod.HasThis)
        {
            return ReceiverKind.Unknown;
        }
        return GetReceiverKind(method, callInstruction, calledMethod.Parameters.Count + 1);
    }

    private static ReceiverKind GetReceiverKind(MethodDefinition method, Instruction consumer, int required)
    {
        for (Instruction? current = consumer.Previous; current is not null; current = current.Previous)
        {
            (int pops, int pushes) = StackDelta(current);
            if (pops == PopAllSentinel)
            {
                return ReceiverKind.Unknown;
            }
            if (pushes >= required)
            {
                if (current.OpCode == OpCodes.Ldarg_0)
                {
                    return method.IsStatic ? ReceiverKind.OtherArgument : ReceiverKind.This;
                }
                if (current.OpCode.Code is Code.Ldarg or Code.Ldarg_1 or Code.Ldarg_2 or Code.Ldarg_3 or Code.Ldarg_S)
                {
                    return ReceiverKind.OtherArgument;
                }
                return ReceiverKind.Unknown;
            }
            required += pops - pushes;
            if (required <= 0)
            {
                return ReceiverKind.Unknown;
            }
        }
        return ReceiverKind.Unknown;
    }

    // ------------------------------------------------------------------
    // Managed-address proof and read/modify/write planning
    // ------------------------------------------------------------------

    private sealed record AddressToken(TypeReference ValueType, FieldReference[] Path)
    {
        public AddressToken Append(FieldReference field)
        {
            var path = new FieldReference[Path.Length + 1];
            Path.CopyTo(path, 0);
            path[^1] = field;
            return new AddressToken(field.FieldType, path);
        }
    }

    private sealed record ManagedAddressAnalysis(
        Instruction? Sink,
        List<FieldReference[]> WritePaths,
        Instruction? ErrorAt,
        string? Error
    )
    {
        public static ManagedAddressAnalysis Success(Instruction sink, List<FieldReference[]> writePaths) =>
            new(sink, writePaths, null, null);

        public static ManagedAddressAnalysis Failure(Instruction at, string error) =>
            new(null, new List<FieldReference[]>(), at, error);
    }

    private sealed record ScalarAddressRewrite(
        MethodDefinition Method,
        Instruction Address,
        WovenField Woven,
        ManagedAddressAnalysis Analysis
    );

    private sealed record ArrayAddressRewrite(
        MethodDefinition Method,
        Instruction FieldLoad,
        Instruction Address,
        WovenArrayField Woven,
        ManagedAddressAnalysis Analysis
    );
}
