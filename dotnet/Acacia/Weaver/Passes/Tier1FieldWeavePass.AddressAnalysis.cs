using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static List<ScalarAddressRewrite> PlanScalarAddressRewrites(
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenField> plan
    )
    {
        var rewrites = new List<ScalarAddressRewrite>();
        var diagnostics = new List<string>();

        foreach (MethodDefinition method in methods)
        {
            HashSet<Instruction> boundaries = CollectBranchTargets(method);
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null || !plan.TryGetValue(definition, out WovenField? woven))
                {
                    continue;
                }

                string? scalarPrefixError = RootPrefixError(instruction, allowReadonly: false);
                if (HasVolatileModifier(definition.FieldType) || scalarPrefixError is not null)
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(
                            woven.DeclaringType,
                            woven.Field,
                            method,
                            instruction,
                            HasVolatileModifier(definition.FieldType)
                                ? "volatile access cannot be preserved by an ECS getter/setter"
                                : scalarPrefixError!
                        )
                    );
                    continue;
                }

                if (instruction.OpCode != OpCodes.Ldflda)
                {
                    continue;
                }

                ManagedAddressAnalysis analysis = AnalyzeManagedAddressUse(
                    method,
                    instruction,
                    fieldReference.FieldType,
                    boundaries
                );
                if (analysis.Error is not null)
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(
                            woven.DeclaringType,
                            woven.Field,
                            method,
                            analysis.ErrorAt ?? instruction,
                            analysis.Error
                        )
                    );
                    continue;
                }

                rewrites.Add(new ScalarAddressRewrite(method, instruction, woven, analysis));
            }
        }

        ThrowManagedAddressDiagnostics(diagnostics);
        return rewrites;
    }

    private static List<ArrayAddressRewrite> PlanArrayAddressRewrites(
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenArrayField> arrayPlan
    )
    {
        var rewrites = new List<ArrayAddressRewrite>();
        var diagnostics = new List<string>();

        foreach (MethodDefinition method in methods)
        {
            HashSet<Instruction> boundaries = CollectBranchTargets(method);
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (instruction.OpCode != OpCodes.Ldfld || instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null || !arrayPlan.TryGetValue(definition, out WovenArrayField? woven))
                {
                    continue;
                }

                string? fieldPrefixError = RootPrefixError(instruction, allowReadonly: false);
                if (HasVolatileModifier(definition.FieldType) || fieldPrefixError is not null)
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(
                            woven.DeclaringType,
                            woven.Field,
                            method,
                            instruction,
                            HasVolatileModifier(definition.FieldType)
                                ? "volatile array access cannot be preserved by native element helpers"
                                : fieldPrefixError!
                        )
                    );
                    continue;
                }

                var ignored = new List<string>();
                (Instruction? consumer, ArrayAccess access) = FindArrayConsumer(
                    method,
                    instruction,
                    boundaries,
                    ignored,
                    woven
                );
                if (consumer is null || access != ArrayAccess.Address)
                {
                    continue;
                }

                string? addressPrefixError = RootPrefixError(consumer, allowReadonly: true);
                if (addressPrefixError is not null)
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(woven.DeclaringType, woven.Field, method, consumer, addressPrefixError)
                    );
                    continue;
                }

                if (
                    boundaries.Contains(instruction)
                    || boundaries.Contains(consumer)
                    || PrefixChain(instruction).Any(boundaries.Contains)
                    || PrefixChain(consumer).Any(boundaries.Contains)
                )
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(
                            woven.DeclaringType,
                            woven.Field,
                            method,
                            consumer,
                            "array address root is entered through a control-flow boundary"
                        )
                    );
                    continue;
                }

                if (!IsValueType(woven.ElementType))
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(
                            woven.DeclaringType,
                            woven.Field,
                            method,
                            consumer,
                            "managed references to reference-type array elements are not ECS-stable"
                        )
                    );
                    continue;
                }

                ManagedAddressAnalysis analysis = AnalyzeManagedAddressUse(
                    method,
                    consumer,
                    woven.ElementType,
                    boundaries,
                    allowWholeValueMutableCalls: woven.ElementKind == ElementMarshalKind.Aggregate
                );
                if (analysis.Error is not null)
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(
                            woven.DeclaringType,
                            woven.Field,
                            method,
                            analysis.ErrorAt ?? consumer,
                            analysis.Error
                        )
                    );
                    continue;
                }
                if (
                    PrefixChain(consumer).Any(prefix => prefix.OpCode == OpCodes.Readonly)
                    && analysis.WritePaths.Count > 0
                )
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(
                            woven.DeclaringType,
                            woven.Field,
                            method,
                            consumer,
                            "readonly ldelema cannot be used by a writable ECS address region"
                        )
                    );
                    continue;
                }

                string? identityHazard = FindArrayIdentityHazard(method, instruction, analysis.Sink!, definition);
                if (identityHazard is not null)
                {
                    diagnostics.Add(
                        ManagedAddressDiagnostic(woven.DeclaringType, woven.Field, method, consumer, identityHazard)
                    );
                    continue;
                }

                rewrites.Add(new ArrayAddressRewrite(method, instruction, consumer, woven, analysis));
            }
        }

        ThrowManagedAddressDiagnostics(diagnostics);
        return rewrites;
    }

    private static ManagedAddressAnalysis AnalyzeManagedAddressUse(
        MethodDefinition method,
        Instruction root,
        TypeReference rootType,
        HashSet<Instruction> boundaries,
        bool allowWholeValueMutableCalls = false,
        bool allowReferenceValueConsumption = false
    )
    {
        var stack = new List<AddressToken?> { new AddressToken(rootType, System.Array.Empty<FieldReference>()) };
        var writePaths = new List<FieldReference[]>();

        for (Instruction? current = root.Next; current is not null; current = current.Next)
        {
            if (boundaries.Contains(current))
            {
                return ManagedAddressAnalysis.Failure(
                    current,
                    "managed address reaches a control-flow or exception-region boundary"
                );
            }

            if (
                allowReferenceValueConsumption
                && current.OpCode.Code == Code.Ret
                && method.ReturnType is not ByReferenceType and not PointerType
                && stack.Count == 1
                && stack[0] is AddressToken returned
                && !IsValueType(returned.ValueType)
            )
            {
                return ManagedAddressAnalysis.Success(current, writePaths);
            }

            if (
                allowReferenceValueConsumption
                && current.OpCode.Code is (Code.Brtrue or Code.Brtrue_S or Code.Brfalse or Code.Brfalse_S)
                && stack.Count > 0
                && stack[^1] is AddressToken tested
                && !IsValueType(tested.ValueType)
            )
            {
                stack.RemoveAt(stack.Count - 1);
                if (!stack.Any(value => value is not null))
                {
                    return ManagedAddressAnalysis.Success(current, writePaths);
                }
                return ManagedAddressAnalysis.Failure(
                    current,
                    "aggregate reference branches while another alias remains live"
                );
            }

            if (IsFlowBreak(current.OpCode))
            {
                string reason =
                    current.OpCode.Code == Code.Ret
                        ? "managed address is returned by reference or remains live at return"
                        : "managed address remains live across control flow";
                return ManagedAddressAnalysis.Failure(current, reason);
            }

            if (current.OpCode == OpCodes.Dup)
            {
                if (stack.Count == 0)
                {
                    return ManagedAddressAnalysis.Failure(
                        current,
                        "stack proof lost the managed-address value before dup"
                    );
                }
                stack.Add(stack[^1]);
                continue;
            }

            int pops = PopCount(current);
            if (pops == PopAllSentinel)
            {
                return ManagedAddressAnalysis.Failure(
                    current,
                    "managed address is cleared by a stack-emptying instruction"
                );
            }

            var popped = new List<AddressToken?>(pops);
            for (int i = 0; i < pops; i++)
            {
                int last = stack.Count - 1;
                if (last >= 0)
                {
                    popped.Add(stack[last]);
                    stack.RemoveAt(last);
                }
                else
                {
                    popped.Add(null);
                }
            }

            if (!popped.Any(value => value is not null))
            {
                PushUnknown(stack, PushCount(current));
                continue;
            }

            string? prefixError = AddressPrefixError(current);
            if (prefixError is not null)
            {
                return ManagedAddressAnalysis.Failure(current, prefixError);
            }

            bool pushesAddress = false;
            AddressToken? pushedAddress = null;
            bool writesAddress = false;
            string? error = null;

            switch (current.OpCode.Code)
            {
                case Code.Ldflda:
                    if (
                        popped.Count != 1
                        || popped[0] is not AddressToken fieldOwner
                        || current.Operand is not FieldReference nestedField
                        || nestedField.Resolve()?.IsStatic == true
                    )
                    {
                        error = "nested ldflda does not consume exactly one proven value-field address";
                        break;
                    }
                    pushedAddress = fieldOwner.Append(nestedField);
                    pushesAddress = true;
                    break;

                case Code.Ldfld:
                    if (
                        popped.Count != 1
                        || popped[0] is not AddressToken loadedOwner
                        || current.Operand is not FieldReference loadedField
                    )
                    {
                        error = "ldfld consumes the managed address in an unproven stack position";
                    }
                    else if (
                        allowWholeValueMutableCalls
                        && CanCarryAggregateMutation(loadedField.FieldType)
                        && !IsReferenceIdentitySlot(loadedField)
                    )
                    {
                        pushedAddress = loadedOwner.Append(loadedField);
                        pushesAddress = true;
                    }
                    break;

                case Code.Stfld:
                    if (
                        popped.Count != 2
                        || popped[1] is not AddressToken storeOwner
                        || popped[0] is not null
                        || current.Operand is not FieldReference storedField
                        || storedField.Resolve()?.IsStatic == true
                    )
                    {
                        error = "stfld does not use the proven managed address solely as its value-type receiver";
                        break;
                    }
                    writePaths.Add(storeOwner.Append(storedField).Path);
                    writesAddress = true;
                    break;

                case Code.Ldobj:
                case Code.Ldind_I:
                case Code.Ldind_I1:
                case Code.Ldind_I2:
                case Code.Ldind_I4:
                case Code.Ldind_I8:
                case Code.Ldind_U1:
                case Code.Ldind_U2:
                case Code.Ldind_U4:
                case Code.Ldind_R4:
                case Code.Ldind_R8:
                case Code.Ldind_Ref:
                    if (popped.Count != 1 || popped[0] is null)
                    {
                        error = "indirect read consumes the managed address in an unproven stack position";
                    }
                    break;

                case Code.Initobj:
                    if (popped.Count != 1 || popped[0] is not AddressToken initTarget)
                    {
                        error = "initobj target is not the proven managed address";
                        break;
                    }
                    writePaths.Add(initTarget.Path);
                    writesAddress = true;
                    break;

                case Code.Stobj:
                case Code.Stind_I:
                case Code.Stind_I1:
                case Code.Stind_I2:
                case Code.Stind_I4:
                case Code.Stind_I8:
                case Code.Stind_R4:
                case Code.Stind_R8:
                case Code.Stind_Ref:
                    if (popped.Count != 2 || popped[1] is not AddressToken indirectTarget || popped[0] is not null)
                    {
                        error = "indirect store does not use the proven managed address solely as its destination";
                        break;
                    }
                    writePaths.Add(indirectTarget.Path);
                    writesAddress = true;
                    break;

                case Code.Ldelema:
                    if (
                        !allowWholeValueMutableCalls
                        || popped.Count != 2
                        || popped[1] is not AddressToken arrayOwner
                        || popped[0] is not null
                        || arrayOwner.ValueType is not ArrayType arrayType
                    )
                    {
                        error = "ldelema does not consume a proven aggregate array and scalar index";
                        break;
                    }
                    pushedAddress = new AddressToken(arrayType.ElementType, arrayOwner.Path);
                    pushesAddress = true;
                    break;

                case Code.Stelem_I:
                case Code.Stelem_I1:
                case Code.Stelem_I2:
                case Code.Stelem_I4:
                case Code.Stelem_I8:
                case Code.Stelem_R4:
                case Code.Stelem_R8:
                case Code.Stelem_Ref:
                case Code.Stelem_Any:
                    if (
                        !allowWholeValueMutableCalls
                        || popped.Count != 3
                        || popped[2] is not AddressToken arrayStore
                        || popped[1] is not null
                        || popped[0] is not null
                    )
                    {
                        error = "array element store does not use the proven aggregate collection receiver";
                        break;
                    }
                    writePaths.Add(arrayStore.Path);
                    writesAddress = true;
                    break;

                case Code.Call:
                case Code.Callvirt:
                    error = AnalyzeReadonlyAddressCall(current, popped);
                    if (
                        allowWholeValueMutableCalls
                        && current.Operand is MethodReference aliasCall
                        && AggregateCallReturnsMutationCarrier(aliasCall)
                        && AggregateCallConsumesTokenReceiver(aliasCall, popped)
                    )
                    {
                        error =
                            $"aggregate instance call '{aliasCall.FullName}' returns a mutable "
                            + "aggregate alias whose subsequent use cannot be proven to write back";
                    }
                    if (
                        allowWholeValueMutableCalls
                        && error is not null
                        && current.Operand is MethodReference valueCall
                        && AggregateTokensAreValueArguments(valueCall, popped)
                    )
                    {
                        error = null;
                    }
                    if (
                        allowWholeValueMutableCalls
                        && error is not null
                        && error.StartsWith("mutable instance call '", System.StringComparison.Ordinal)
                        && current.Operand is MethodReference mutableCall
                    )
                    {
                        int receiverIndex = mutableCall.Parameters.Count;
                        if (
                            mutableCall.HasThis
                            && receiverIndex < popped.Count
                            && popped[receiverIndex] is AddressToken mutableReceiver
                        )
                        {
                            if (!IsKnownNonMutatingAggregateCall(mutableCall))
                            {
                                writePaths.Add(mutableReceiver.Path);
                                writesAddress = true;
                            }
                            error = null;
                        }
                    }
                    break;

                case Code.Pop:
                    if (
                        allowReferenceValueConsumption
                        && popped.Count == 1
                        && popped[0] is AddressToken discarded
                        && !IsValueType(discarded.ValueType)
                    )
                    {
                        break;
                    }
                    error = "managed address is discarded instead of completing a bounded leaf read or write";
                    break;

                case Code.Ceq:
                case Code.Cgt:
                case Code.Cgt_Un:
                    if (
                        !allowReferenceValueConsumption
                        || popped.Any(value => value is AddressToken compared && IsValueType(compared.ValueType))
                    )
                    {
                        error = $"opcode '{current.OpCode.Name}' consumes the managed address in an unsupported shape";
                    }
                    break;

                case Code.Stloc:
                case Code.Stloc_0:
                case Code.Stloc_1:
                case Code.Stloc_2:
                case Code.Stloc_3:
                case Code.Stloc_S:
                    error = "managed address escapes into a byref local";
                    break;

                case Code.Starg:
                case Code.Starg_S:
                    error = "managed address is forwarded through a byref argument";
                    break;

                case Code.Cpobj:
                case Code.Cpblk:
                case Code.Initblk:
                    error = $"raw memory operation '{current.OpCode.Name}' cannot preserve ECS leaf writeback";
                    break;

                case Code.Conv_I:
                case Code.Conv_U:
                case Code.Calli:
                case Code.Localloc:
                case Code.Mkrefany:
                case Code.Refanyval:
                case Code.Refanytype:
                    error = $"unsafe managed-address operation '{current.OpCode.Name}' escapes native ECS storage";
                    break;

                default:
                    error = $"opcode '{current.OpCode.Name}' consumes the managed address in an unsupported shape";
                    break;
            }

            if (error is not null)
            {
                return ManagedAddressAnalysis.Failure(current, error);
            }

            if (pushesAddress)
            {
                stack.Add(pushedAddress);
            }
            else
            {
                PushUnknown(stack, PushCount(current));
            }

            if (writesAddress && stack.Any(value => value is not null))
            {
                return ManagedAddressAnalysis.Failure(
                    current,
                    "a managed-address write occurs while another alias remains live; "
                        + "split the mutations into separate value assignments"
                );
            }

            if (!stack.Any(value => value is not null))
            {
                return ManagedAddressAnalysis.Success(current, writePaths);
            }
        }

        return ManagedAddressAnalysis.Failure(root, "managed address is never fully consumed in the method body");
    }
}
