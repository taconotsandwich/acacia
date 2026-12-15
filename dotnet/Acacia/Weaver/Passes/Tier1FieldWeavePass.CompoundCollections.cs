using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static bool TryPlanConcreteIndexerConsumer(
        ModuleDefinition module,
        MethodDefinition method,
        Instruction producer,
        string sourceCollectionFullName,
        TypeDefinition targetCollection,
        TypeReference[] typeArguments,
        HashSet<Instruction> branchTargets,
        out Instruction? call,
        out MethodReference? target,
        out bool isGetter
    )
    {
        call = null;
        target = null;
        isGetter = false;
        (Instruction? consumer, int depth, int pops, string? diagnostic) = FindCollectionConsumer(producer);
        if (
            consumer is null
            || diagnostic is not null
            || !IsStraightLineRange(producer, consumer, branchTargets)
            || consumer.Operand is not MethodReference called
            || (consumer.OpCode != OpCodes.Call && consumer.OpCode != OpCodes.Callvirt)
            || !called.HasThis
            || pops - depth != 0
            || SafeResolve(called.DeclaringType)?.FullName != sourceCollectionFullName
            || !IsIndexerGetOrSet(called, out isGetter)
        )
        {
            return false;
        }

        MethodDefinition? member = FindShimMember(targetCollection, called);
        if (member is null)
        {
            return false;
        }

        call = consumer;
        target = MakeMemberRef(module, member, typeArguments);
        return true;
    }

    private static bool TryPlanDuplicatedIndexerPair(
        ModuleDefinition module,
        MethodDefinition method,
        Instruction load,
        string sourceCollectionFullName,
        TypeDefinition targetCollection,
        TypeReference[] typeArguments,
        HashSet<Instruction> branchTargets,
        out Instruction? getter,
        out MethodReference? getterTarget,
        out Instruction? setter,
        out MethodReference? setterTarget
    )
    {
        getter = null;
        getterTarget = null;
        setter = null;
        setterTarget = null;

        int depth = 1;
        Instruction? duplicate = null;
        Instruction? pairedGetter = null;
        Instruction? terminal = null;
        MethodReference? terminalCall = null;
        for (Instruction? current = load.Next; current is not null; current = current.Next)
        {
            if (branchTargets.Contains(current) || IsFlowBreak(current.OpCode))
            {
                return false;
            }

            (int pops, int pushes) = StackDelta(current);
            if (pops == PopAllSentinel || depth - pops < 0)
            {
                return false;
            }

            if (current.OpCode == OpCodes.Dup)
            {
                if (duplicate is not null || depth != 1)
                {
                    return false;
                }
                duplicate = current;
            }
            else if (
                (current.OpCode == OpCodes.Call || current.OpCode == OpCodes.Callvirt)
                && current.Operand is MethodReference called
                && SafeResolve(called.DeclaringType)?.FullName == sourceCollectionFullName
            )
            {
                if (
                    called.HasThis
                    && called.Name == "set_Item"
                    && called.Parameters.Count == 2
                    && depth + pushes - pops == 0
                )
                {
                    terminal = current;
                    terminalCall = called;
                    break;
                }

                if (
                    !called.HasThis
                    || pairedGetter is not null
                    || duplicate is null
                    || called.Name != "get_Item"
                    || called.Parameters.Count != 1
                    || depth - pops != 1
                    || !OnlyIndexerArgumentsBetween(duplicate, current, called)
                )
                {
                    return false;
                }
                pairedGetter = current;
            }

            if (current.OpCode != OpCodes.Dup && depth - pops < 1)
            {
                return false;
            }

            depth += pushes - pops;
            if (depth == 0)
            {
                return false;
            }
        }

        if (
            terminal is null
            || terminalCall is null
            || pairedGetter?.Operand is not MethodReference getterCall
            || !IsStraightLineRange(load, terminal, branchTargets)
        )
        {
            return false;
        }
        MethodDefinition? getterMember = FindShimMember(targetCollection, getterCall);
        MethodDefinition? setterMember = FindShimMember(targetCollection, terminalCall);
        if (getterMember is null || setterMember is null)
        {
            return false;
        }

        getter = pairedGetter;
        getterTarget = MakeMemberRef(module, getterMember, typeArguments);
        setter = terminal;
        setterTarget = MakeMemberRef(module, setterMember, typeArguments);
        return true;
    }

    private static bool OnlyIndexerArgumentsBetween(Instruction duplicate, Instruction call, MethodReference called)
    {
        int pushes = 0;
        for (Instruction? current = duplicate.Next; current is not null && current != call; current = current.Next)
        {
            (int pops, int produced) = StackDelta(current);
            if (pops != 0 || produced == 0 || IsFlowBreak(current.OpCode))
            {
                return false;
            }
            pushes += produced;
        }
        return pushes == called.Parameters.Count;
    }

    private static bool IsStraightLineRange(
        Instruction producer,
        Instruction consumer,
        HashSet<Instruction> branchTargets
    )
    {
        for (Instruction? current = producer.Next; current is not null; current = current.Next)
        {
            if (branchTargets.Contains(current) || (current != consumer && IsFlowBreak(current.OpCode)))
            {
                return false;
            }
            if (current == consumer)
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsIndexerGetOrSet(MethodReference method, out bool isGetter)
    {
        isGetter = method.Name == "get_Item" && method.Parameters.Count == 1;
        return isGetter || method.Name == "set_Item" && method.Parameters.Count == 2;
    }

    private static bool SameTypeArguments(IList<TypeReference> left, IReadOnlyList<TypeReference> right)
    {
        if (left.Count != right.Count)
        {
            return false;
        }
        for (int i = 0; i < left.Count; i++)
        {
            if (left[i].FullName != right[i].FullName)
            {
                return false;
            }
        }
        return true;
    }

    private static void ApplyCompoundCollectionRewrite(CompoundCollectionRewrite rewrite)
    {
        foreach (CompoundCollectionLocal local in rewrite.Locals)
        {
            local.Local.VariableType = local.TargetType;
        }
        foreach ((Instruction load, MethodDefinition shimGetter) in rewrite.FieldLoads)
        {
            load.OpCode = OpCodes.Call;
            load.Operand = shimGetter;
        }
        foreach ((Instruction call, MethodReference target) in rewrite.Redirects)
        {
            call.Operand = target;
        }
    }

    private static string SignatureShape(TypeReference type, TypeReference declaringType)
    {
        if (type is GenericParameter generic)
        {
            return generic.Type == GenericParameterType.Method ? $"M{generic.Position}" : $"T{generic.Position}";
        }

        return type switch
        {
            ByReferenceType byReference => "&" + SignatureShape(byReference.ElementType, declaringType),
            PointerType pointer => "*" + SignatureShape(pointer.ElementType, declaringType),
            ArrayType array => $"[{array.Rank}]" + SignatureShape(array.ElementType, declaringType),
            GenericInstanceType instance => instance.ElementType.FullName
                + "<"
                + string.Join(",", instance.GenericArguments.Select(a => SignatureShape(a, declaringType)))
                + ">",
            _ => type.FullName,
        };
    }

    /// <summary>
    /// True when the live view is assignable to <paramref name="target"/> through
    /// an interface the view implements. Concrete <c>List&lt;T&gt;</c> and
    /// <see cref="object"/> targets are rejected because they require concrete/null
    /// identity semantics the live view cannot preserve.
    /// </summary>
    private static bool IsShimAssignable(WeaveApi api, TypeReference target)
    {
        TypeDefinition? resolved = target.Resolve();
        if (resolved is null)
        {
            return false;
        }

        if (resolved.FullName == ListOpenTypeFullName)
        {
            return false;
        }

        return resolved.IsInterface && api.ShimInterfaceClosure.Contains(resolved.FullName);
    }

    /// <summary>The slot type a non-call consumer stores the list into, or null.</summary>
    private static TypeReference? SinkTargetType(MethodDefinition method, Instruction instruction)
    {
        switch (instruction.OpCode.Code)
        {
            case Code.Stloc_0:
            case Code.Stloc_1:
            case Code.Stloc_2:
            case Code.Stloc_3:
            case Code.Stloc_S:
            case Code.Stloc:
                return StoreLocal(method, instruction)?.VariableType;
            case Code.Starg_S:
            case Code.Starg:
                return (instruction.Operand as ParameterReference)?.ParameterType;
            case Code.Stfld:
            case Code.Stsfld:
                return (instruction.Operand as FieldReference)?.FieldType;
            case Code.Ret:
                return method.ReturnType.MetadataType == MetadataType.Void ? null : method.ReturnType;
            default:
                return null;
        }
    }

    private static VariableDefinition? StoreLocal(MethodDefinition method, Instruction instruction)
    {
        switch (instruction.OpCode.Code)
        {
            case Code.Stloc_0:
                return VariableAt(method, 0);
            case Code.Stloc_1:
                return VariableAt(method, 1);
            case Code.Stloc_2:
                return VariableAt(method, 2);
            case Code.Stloc_3:
                return VariableAt(method, 3);
            case Code.Stloc_S:
            case Code.Stloc:
                return instruction.Operand as VariableDefinition;
            default:
                return null;
        }
    }

    private static VariableDefinition? VariableAt(MethodDefinition method, int index) =>
        index < method.Body.Variables.Count ? method.Body.Variables[index] : null;

    private static bool LoadsLocalValue(MethodDefinition method, Instruction instruction, VariableDefinition local) =>
        instruction.OpCode.Code switch
        {
            Code.Ldloc_0 => ReferenceEquals(VariableAt(method, 0), local),
            Code.Ldloc_1 => ReferenceEquals(VariableAt(method, 1), local),
            Code.Ldloc_2 => ReferenceEquals(VariableAt(method, 2), local),
            Code.Ldloc_3 => ReferenceEquals(VariableAt(method, 3), local),
            Code.Ldloc or Code.Ldloc_S => ReferenceEquals(instruction.Operand, local),
            _ => false,
        };

    private static bool LoadsLocalAddress(Instruction instruction, VariableDefinition local) =>
        (instruction.OpCode.Code is Code.Ldloca or Code.Ldloca_S) && ReferenceEquals(instruction.Operand, local);

    private static string ListDiag(WovenListField woven, MethodDefinition method, Instruction at, string reason) =>
        $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (List): {reason} in "
        + $"{method.FullName} at IL_{at.Offset:x4}";

    private sealed class LiveCollectionUse
    {
        public List<(Instruction Instruction, MethodReference Target)> Redirects { get; } = new();
        public List<EnumeratorRetype> Enumerators { get; } = new();
        public List<ViewLocalRetype> ViewLocals { get; } = new();
        public string? Diagnostic { get; set; }
    }

    private sealed record EnumeratorRetype(
        VariableDefinition Local,
        string SourceEnumeratorFullName,
        TypeDefinition TargetEnumerator,
        TypeReference[] TypeArguments
    );

    private sealed record ViewLocalRetype(
        VariableDefinition Local,
        TypeDefinition TargetView,
        TypeReference[] TypeArguments
    );

    private enum DictionaryProjection
    {
        Keys,
        Values,
    }

    private static void RewriteDictionaryFieldAccess(
        ModuleDefinition module,
        WeaveApi api,
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenDictionaryField> dictionaryPlan
    )
    {
        if (dictionaryPlan.Count == 0)
        {
            return;
        }

        var diagnostics = new List<string>();
        var compoundFields = dictionaryPlan.ToDictionary(
            pair => pair.Key,
            pair => new CompoundCollectionField(
                pair.Value.ShimGetter,
                new[] { pair.Value.KeyType, pair.Value.ValueType }
            )
        );
        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            CompoundCollectionRewrite compound = PlanCompoundCollectionIndexers(
                module,
                method,
                compoundFields,
                DictionaryOpenTypeFullName,
                api.AcaciaScriptDictionaryDef
            );
            ApplyCompoundCollectionRewrite(compound);
            var loads = new List<(Instruction Load, WovenDictionaryField Woven, LiveCollectionUse Use)>();
            var stores = new List<(Instruction Store, WovenDictionaryField Woven, bool Drop)>();

            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? field = fieldReference.Resolve();
                if (field is null || !dictionaryPlan.TryGetValue(field, out WovenDictionaryField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    LiveCollectionUse use = AnalyzeDictionaryLoad(module, api, method, instruction, woven);
                    if (use.Diagnostic is not null)
                    {
                        diagnostics.Add(DictionaryDiag(woven, method, instruction, use.Diagnostic));
                    }
                    else
                    {
                        loads.Add((instruction, woven, use));
                    }
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (AssignedByDirectUnsupportedComparerConstruction(instruction, DictionaryOpenTypeFullName))
                    {
                        diagnostics.Add(
                            DictionaryDiag(
                                woven,
                                method,
                                instruction,
                                "an assigned Dictionary<TKey,TValue> is constructed with a custom comparer"
                            )
                        );
                        continue;
                    }

                    bool constructorScratch =
                        isConstructor
                        && method.DeclaringType == woven.Field.DeclaringType
                        && IsThisFieldReceiver(method, instruction);
                    if (!constructorScratch || !woven.PreserveConstructorScratch)
                    {
                        stores.Add((instruction, woven, constructorScratch));
                    }
                }
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    diagnostics.Add(
                        DictionaryDiag(
                            woven,
                            method,
                            instruction,
                            "the dictionary field is taken by managed address (ldflda)"
                        )
                    );
                }
            }

            foreach ((Instruction load, WovenDictionaryField woven, LiveCollectionUse use) in loads)
            {
                load.OpCode = OpCodes.Call;
                load.Operand = woven.ShimGetter;
                foreach ((Instruction consumer, MethodReference target) in use.Redirects)
                {
                    consumer.Operand = target;
                }
                foreach (ViewLocalRetype viewLocal in use.ViewLocals)
                {
                    viewLocal.Local.VariableType = MakeClosedType(
                        module,
                        viewLocal.TargetView,
                        viewLocal.TypeArguments
                    );
                }
                foreach (EnumeratorRetype enumerator in use.Enumerators)
                {
                    RedirectCollectionEnumerator(module, method, enumerator);
                }
            }

            foreach ((Instruction store, WovenDictionaryField woven, bool drop) in stores)
            {
                if (drop)
                {
                    store.OpCode = OpCodes.Pop;
                    store.Operand = null;
                    il.InsertAfter(store, il.Create(OpCodes.Pop));
                }
                else
                {
                    store.OpCode = OpCodes.Call;
                    store.Operand = woven.SetAll;
                }
            }
        }

        if (diagnostics.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized Dictionary<TKey,TValue> field is used in a shape the live-view rewrite "
                    + "cannot weave. Supported dictionary members, foreach, Keys/Values traversal, whole-field "
                    + "assignment, and interface/LINQ uses remain live. Custom comparers, CollectionsMarshal ref "
                    + "access, concrete Dictionary/KeyCollection/ValueCollection sinks, and unsupported concrete "
                    + "members are not supported. Sites:\n"
                    + string.Join("\n", diagnostics)
            );
        }
    }
}
