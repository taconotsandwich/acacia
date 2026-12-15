using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void EmitLoadAggregateRootLeafValue(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        AggregateRootLeaf leaf
    )
    {
        ResolvedAggregateSegment terminal = leaf.Segments[^1];
        VariableDefinition parent = AggregateLeafParentLocal(root, nodeLocals, leaf.Segments);
        EmitLoadAggregateField(module, il, parent, terminal);
    }

    private static void EmitRequiredAggregateEncodeDelegate(
        ModuleDefinition module,
        ILProcessor il,
        AggregateRoleCodec? codec,
        TypeReference valueType
    )
    {
        if (codec is null)
        {
            throw new WeaverException($"aggregate staging for '{valueType.FullName}' is missing its encoder.");
        }
        EmitAggregateCodecDelegate(module, il, codec.Encode, valueType, new ArrayType(module.TypeSystem.Byte));
    }

    private static Dictionary<string, VariableDefinition> CreateAggregateNodeLocals(
        ModuleDefinition module,
        MethodDefinition method,
        IReadOnlyList<AggregateNode> nodes
    )
    {
        var result = new Dictionary<string, VariableDefinition>(System.StringComparer.Ordinal);
        foreach (AggregateNode node in nodes)
        {
            var local = new VariableDefinition(module.ImportReference(node.ValueType));
            method.Body.Variables.Add(local);
            result.Add(node.Key, local);
        }
        return result;
    }

    private static void EmitInitializeAggregateLocal(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition local,
        TypeReference type
    )
    {
        if (IsValueType(type))
        {
            TypeDefinition? definition = SafeResolve(type);
            MethodDefinition? constructor = definition?.Methods.FirstOrDefault(method =>
                method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0
            );
            if (constructor is not null)
            {
                il.Emit(OpCodes.Newobj, CloseAggregateHostMethod(module, constructor, type));
                il.Emit(OpCodes.Stloc, local);
            }
            else
            {
                il.Emit(OpCodes.Ldloca, local);
                il.Emit(OpCodes.Initobj, type);
            }
        }
        else
        {
            EmitCreateAggregateClass(module, il, type);
            il.Emit(OpCodes.Stloc, local);
        }
    }

    private static VariableDefinition AggregateLeafParentLocal(
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodes,
        IReadOnlyList<ResolvedAggregateSegment> segments
    )
    {
        if (segments.Count == 1)
        {
            return root;
        }
        string key = string.Join("\u001f", segments.Take(segments.Count - 1).Select(segment => segment.Field.Name));
        return nodes[key];
    }

    private static void AssembleAggregateNodes(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition root,
        IReadOnlyDictionary<string, VariableDefinition> nodeLocals,
        IReadOnlyList<AggregateNode> nodes
    )
    {
        foreach (AggregateNode node in nodes.OrderByDescending(candidate => candidate.Depth))
        {
            VariableDefinition parent = node.ParentKey.Length == 0 ? root : nodeLocals[node.ParentKey];
            EmitLoadAggregateReceiver(il, parent, node.Segment.OwnerType);
            il.Emit(OpCodes.Ldloc, nodeLocals[node.Key]);
            il.Emit(
                OpCodes.Call,
                CloseAggregateAccessor(module, node.Segment.Accessors.Setter, node.Segment.OwnerType)
            );
        }
    }

    private static void EmitNormalizeAndRejectAggregateClass(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition local,
        TypeReference type,
        string site
    )
    {
        var nonNull = Instruction.Create(OpCodes.Nop);
        var exact = Instruction.Create(OpCodes.Nop);
        il.Emit(OpCodes.Ldloc, local);
        il.Emit(OpCodes.Brtrue, nonNull);
        EmitCreateAggregateClass(module, il, type);
        il.Emit(OpCodes.Stloc, local);
        il.Emit(OpCodes.Br, exact);
        il.Append(nonNull);
        il.Emit(OpCodes.Ldloc, local);
        il.Emit(
            OpCodes.Callvirt,
            module.ImportReference(typeof(object).GetMethod(nameof(object.GetType), Type.EmptyTypes)!)
        );
        il.Emit(OpCodes.Ldtoken, type);
        il.Emit(
            OpCodes.Call,
            module.ImportReference(
                typeof(Type).GetMethod(nameof(Type.GetTypeFromHandle), new[] { typeof(RuntimeTypeHandle) })!
            )
        );
        il.Emit(OpCodes.Ceq);
        il.Emit(OpCodes.Brtrue, exact);
        il.Emit(OpCodes.Ldstr, $"aggregate field '{site}' rejects runtime subtypes of '{type.FullName}'.");
        il.Emit(
            OpCodes.Newobj,
            module.ImportReference(typeof(InvalidOperationException).GetConstructor(new[] { typeof(string) })!)
        );
        il.Emit(OpCodes.Throw);
        il.Append(exact);
    }

    private static List<AggregateMutationRewrite> PlanAggregateMutations(
        IReadOnlyList<MethodDefinition> methods,
        IReadOnlyDictionary<FieldDefinition, WovenAggregateField> plan
    )
    {
        var rewrites = new List<AggregateMutationRewrite>();
        var diagnostics = new List<string>();
        foreach (MethodDefinition method in methods)
        {
            HashSet<Instruction> boundaries = CollectBranchTargets(method);
            foreach (Instruction instruction in method.Body.Instructions)
            {
                if (
                    instruction.Operand is not FieldReference reference
                    || reference.Resolve() is not FieldDefinition definition
                    || !plan.TryGetValue(definition, out WovenAggregateField? woven)
                )
                {
                    continue;
                }
                if (
                    woven.PreserveConstructorScratch
                    && method.IsConstructor
                    && !method.IsStatic
                    && method.DeclaringType == woven.Field.DeclaringType
                )
                {
                    continue;
                }

                bool addressRoot = instruction.OpCode == OpCodes.Ldflda;
                bool classValueRoot = instruction.OpCode == OpCodes.Ldfld && !IsValueType(woven.Field.FieldType);
                if (!addressRoot && !classValueRoot)
                {
                    continue;
                }
                if (classValueRoot && NextNonNop(instruction)?.OpCode == OpCodes.Ret)
                {
                    continue;
                }

                ManagedAddressAnalysis analysis = AnalyzeManagedAddressUse(
                    method,
                    instruction,
                    woven.Field.FieldType,
                    boundaries,
                    allowWholeValueMutableCalls: true,
                    allowReferenceValueConsumption: classValueRoot
                );
                if (analysis.Error is not null)
                {
                    if (classValueRoot && IsBenignAggregateValueReadFailure(method, woven.Field, analysis, boundaries))
                    {
                        continue;
                    }
                    diagnostics.Add(
                        $"  {woven.Field.FullName} (aggregate): {analysis.Error} in "
                            + $"'{method.FullName}' at IL_{(analysis.ErrorAt ?? instruction).Offset:x4}"
                    );
                    continue;
                }
                if (analysis.WritePaths.Count == 0)
                {
                    if (addressRoot)
                    {
                        rewrites.Add(new AggregateMutationRewrite(method, instruction, woven, analysis, addressRoot));
                    }
                    continue;
                }
                rewrites.Add(new AggregateMutationRewrite(method, instruction, woven, analysis, addressRoot));
            }
        }

        if (diagnostics.Count > 0)
        {
            throw new WeaverException(
                "an aggregate ECS-backed field mutation cannot be woven safely. Aggregate mutations "
                    + "must be straight-line, bounded, non-escaping read/modify/write regions. Sites:\n"
                    + string.Join("\n", diagnostics)
            );
        }
        return rewrites;
    }

    private static Instruction? NextNonNop(Instruction instruction)
    {
        for (Instruction? current = instruction.Next; current is not null; current = current.Next)
        {
            if (current.OpCode != OpCodes.Nop)
            {
                return current;
            }
        }
        return null;
    }

    private static bool IsBenignAggregateValueReadFailure(
        MethodDefinition method,
        FieldDefinition rootField,
        ManagedAddressAnalysis analysis,
        HashSet<Instruction> boundaries
    )
    {
        if (analysis.ErrorAt?.OpCode == OpCodes.Pop)
        {
            return true;
        }

        VariableDefinition? local = analysis.ErrorAt is null ? null : StoreLocal(method, analysis.ErrorAt);
        if (local is null)
        {
            return false;
        }

        return AggregateLocalUsesAreBenign(
            method,
            local,
            analysis.ErrorAt!,
            rootField,
            boundaries,
            new HashSet<VariableDefinition>()
        );
    }

    private static bool AggregateLocalUsesAreBenign(
        MethodDefinition method,
        VariableDefinition local,
        Instruction storedAt,
        FieldDefinition rootField,
        HashSet<Instruction> boundaries,
        HashSet<VariableDefinition> activeLocals
    )
    {
        if (!activeLocals.Add(local))
        {
            return false;
        }

        for (Instruction? current = storedAt.Next; current is not null; current = current.Next)
        {
            if (ReferenceEquals(StoreLocal(method, current), local))
            {
                break;
            }
            if (LoadsLocalAddress(current, local))
            {
                return false;
            }
            if (!LoadsLocalValue(method, current, local))
            {
                continue;
            }
            if (IsAggregateLocalWritebackLoad(current, rootField))
            {
                continue;
            }

            ManagedAddressAnalysis use = AnalyzeManagedAddressUse(
                method,
                current,
                rootField.FieldType,
                boundaries,
                allowWholeValueMutableCalls: true,
                allowReferenceValueConsumption: true
            );
            if (use.WritePaths.Count != 0 && !HasAggregateLocalWritebackAfter(method, local, use.Sink!, rootField))
            {
                return false;
            }
            if (use.Error is not null)
            {
                VariableDefinition? copiedLocal = use.ErrorAt is null ? null : StoreLocal(method, use.ErrorAt);
                if (copiedLocal is not null)
                {
                    if (
                        copiedLocal.VariableType is ByReferenceType
                        || !AggregateLocalUsesAreBenign(
                            method,
                            copiedLocal,
                            use.ErrorAt!,
                            rootField,
                            boundaries,
                            activeLocals
                        )
                    )
                    {
                        return false;
                    }
                    continue;
                }
                if (
                    AggregateFailedLocalUseMayMutate(
                        method,
                        current,
                        use.ErrorAt!,
                        use.Error,
                        local,
                        rootField,
                        boundaries
                    )
                )
                {
                    return false;
                }
            }
        }
        activeLocals.Remove(local);
        return true;
    }

    private static bool IsAggregateLocalWritebackLoad(Instruction load, FieldDefinition rootField)
    {
        Instruction? next = NextNonNop(load);
        return next?.OpCode == OpCodes.Stfld
            && next.Operand is FieldReference reference
            && reference.Resolve() == rootField;
    }

    private static bool HasAggregateLocalWritebackAfter(
        MethodDefinition method,
        VariableDefinition local,
        Instruction after,
        FieldDefinition rootField
    )
    {
        for (Instruction? current = after.Next; current is not null; current = current.Next)
        {
            if (ReferenceEquals(StoreLocal(method, current), local))
            {
                return false;
            }
            if (LoadsLocalValue(method, current, local) && IsAggregateLocalWritebackLoad(current, rootField))
            {
                return true;
            }
        }
        return false;
    }

    private static bool AggregateFailedLocalUseMayMutate(
        MethodDefinition method,
        Instruction load,
        Instruction errorAt,
        string error,
        VariableDefinition local,
        FieldDefinition rootField,
        HashSet<Instruction> boundaries
    )
    {
        if (errorAt.OpCode.Code is Code.Call or Code.Callvirt)
        {
            return true;
        }
        if (
            error == "aggregate reference branches while another alias remains live"
            && errorAt.Operand is Instruction branchTarget
            && branchTarget.Previous is not null
        )
        {
            var branchBoundaries = new HashSet<Instruction>(boundaries);
            branchBoundaries.Remove(branchTarget);
            ManagedAddressAnalysis branchUse = AnalyzeManagedAddressUse(
                method,
                branchTarget.Previous,
                rootField.FieldType,
                branchBoundaries,
                allowWholeValueMutableCalls: true,
                allowReferenceValueConsumption: true
            );
            return branchUse.WritePaths.Count != 0
                || branchUse.Error is not null && IsAggregateMutationSink(branchUse.ErrorAt!);
        }

        if (IsAggregateMutationSink(errorAt))
        {
            return true;
        }

        bool crossesControlFlow = IsFlowBreak(errorAt.OpCode) || CollectBranchTargets(method).Contains(errorAt);
        if (!crossesControlFlow)
        {
            return false;
        }

        for (Instruction? current = errorAt.Next; current is not null; current = current.Next)
        {
            if (
                ReferenceEquals(StoreLocal(method, current), local)
                || !ReferenceEquals(current, load) && LoadsLocalValue(method, current, local)
            )
            {
                return false;
            }
            if (IsAggregateMutationSink(current))
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsAggregateMutationSink(Instruction instruction)
    {
        if (
            instruction.OpCode.Code
            is Code.Stfld
                or Code.Stobj
                or Code.Initobj
                or Code.Stind_I
                or Code.Stind_I1
                or Code.Stind_I2
                or Code.Stind_I4
                or Code.Stind_I8
                or Code.Stind_R4
                or Code.Stind_R8
                or Code.Stind_Ref
                or Code.Stelem_I
                or Code.Stelem_I1
                or Code.Stelem_I2
                or Code.Stelem_I4
                or Code.Stelem_I8
                or Code.Stelem_R4
                or Code.Stelem_R8
                or Code.Stelem_Ref
                or Code.Stelem_Any
        )
        {
            return true;
        }
        if (
            instruction.OpCode.Code is not (Code.Call or Code.Callvirt)
            || instruction.Operand is not MethodReference called
            || IsKnownNonMutatingAggregateCall(called)
        )
        {
            return false;
        }
        return called.HasThis && CanCarryAggregateMutation(called.DeclaringType);
    }
}
