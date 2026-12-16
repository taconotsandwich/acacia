using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void RewriteListFieldAccess(
        ModuleDefinition module,
        WeaveApi api,
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenListField> listPlan
    )
    {
        if (listPlan.Count == 0)
        {
            return;
        }

        var diagnostics = new List<string>();
        var compoundFields = listPlan.ToDictionary(
            pair => pair.Key,
            pair => new CompoundCollectionField(pair.Value.ShimGetter, new[] { pair.Value.ElementType })
        );

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();

            CompoundCollectionRewrite compound = PlanCompoundCollectionIndexers(
                module,
                method,
                compoundFields,
                ListOpenTypeFullName,
                api.AcaciaScriptListDef
            );
            ApplyCompoundCollectionRewrite(compound);

            var ldfldRewrites = new List<(Instruction Ldfld, MethodReference ShimGetter)>();
            var callRedirects = new List<(Instruction Consumer, MethodReference Target)>();
            var foreachLoops = new List<(VariableDefinition Local, WovenListField Woven)>();
            var setAlls = new List<(Instruction Stfld, MethodReference Target)>();
            var ctorDrops = new List<Instruction>();

            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null || !listPlan.TryGetValue(definition, out WovenListField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    ListConsumer result = FindListConsumer(module, api, method, instruction, woven);
                    switch (result.Kind)
                    {
                        case ListConsumerKind.Member:
                            ldfldRewrites.Add((instruction, woven.ShimGetter));
                            callRedirects.Add((result.Consumer!, result.Target!));
                            break;
                        case ListConsumerKind.Foreach:
                            ldfldRewrites.Add((instruction, woven.ShimGetter));
                            callRedirects.Add((result.Consumer!, result.Target!));
                            foreachLoops.Add((result.EnumeratorLocal!, woven));
                            break;
                        case ListConsumerKind.Escape:
                            ldfldRewrites.Add((instruction, woven.ShimGetter));
                            break;
                        default:
                            diagnostics.Add(ListDiag(woven, method, instruction, result.Diagnostic!));
                            break;
                    }
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (
                        isConstructor
                        && method.DeclaringType == woven.Field.DeclaringType
                        && IsThisFieldReceiver(method, instruction)
                    )
                    {
                        if (!woven.PreserveConstructorScratch)
                        {
                            ctorDrops.Add(instruction);
                        }
                    }
                    else
                    {
                        setAlls.Add((instruction, woven.SetAll));
                    }
                }
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    diagnostics.Add(
                        ListDiag(woven, method, instruction, "the list field is taken by managed address (ldflda)")
                    );
                }
            }

            // Apply after collecting. The operand/opcode swaps preserve per-instruction
            // net stack effects; only the constructor drop inserts (a trailing Pop),
            // which is safe once collection over the pristine stream is done.
            foreach ((Instruction ldfld, MethodReference shimGetter) in ldfldRewrites)
            {
                ldfld.OpCode = OpCodes.Call;
                ldfld.Operand = shimGetter;
            }

            foreach ((Instruction consumer, MethodReference target) in callRedirects)
            {
                consumer.Operand = target;
            }

            foreach ((VariableDefinition local, WovenListField woven) in foreachLoops)
            {
                RedirectForeachEnumerator(module, api, method, local, woven);
            }

            foreach ((Instruction stfld, MethodReference target) in setAlls)
            {
                stfld.OpCode = OpCodes.Call;
                stfld.Operand = target;
            }

            foreach (Instruction stfld in ctorDrops)
            {
                stfld.OpCode = OpCodes.Pop;
                stfld.Operand = null;
                il.InsertAfter(stfld, il.Create(OpCodes.Pop));
            }
        }

        if (diagnostics.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized List<T> field is used in a shape the live-view rewrite cannot weave. The "
                    + "supported surface is the indexer, Count, Add, Insert, Remove, RemoveAt, Clear, Contains, "
                    + "IndexOf, CopyTo, ToArray, AddRange, foreach, whole-list assignment (list = new List<T>{ ... } "
                    + "or list = null), and use as any interface List<T> implements (IEnumerable<T>/IList<T>/… — so "
                    + "LINQ works). To hand the list to code that needs a concrete List<T>, pass list.ToList() for an "
                    + "independent copy. Sites:\n"
                    + string.Join("\n", diagnostics)
            );
        }
    }

    /// <summary>
    /// Walk forward from a <c>ldfld list</c> to the single instruction that consumes
    /// the pushed reference, simulating stack depth. Unlike the array fusion the
    /// pushed value survives the rewrite (it becomes a shim), so the walk tolerates
    /// control flow in the argument region: it follows unconditional branches and
    /// falls through conditional ones (ECMA guarantees a consistent stack depth at
    /// every merge), which is what lets a cached-lambda argument — the shape LINQ
    /// emits — reach its call. Returns how the consumer is handled.
    /// </summary>
    private static ListConsumer FindListConsumer(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction ldfld,
        WovenListField woven
    )
    {
        const int guardDepth = 1;
        int depth = guardDepth;
        var visited = new HashSet<Instruction>();

        for (Instruction? cur = ldfld.Next; cur is not null; )
        {
            if (!visited.Add(cur))
            {
                return ListConsumer.Diag("the list reference flows through a cycle before it is consumed");
            }

            if (cur.OpCode.Code is Code.Leave or Code.Leave_S)
            {
                return ListConsumer.Diag("the list reference is live across a protected-region exit (leave)");
            }

            (int pops, int pushes) = StackDelta(cur);
            if (pops == PopAllSentinel)
            {
                return ListConsumer.Diag("the list reference is cleared by a stack-emptying instruction");
            }

            if (depth - pops < guardDepth)
            {
                return ClassifyListConsumer(module, api, method, cur, depth, pops, woven);
            }

            depth += pushes - pops;

            if (cur.OpCode.FlowControl == FlowControl.Branch)
            {
                // Unconditional branch: its fall-through is dead code, so follow the
                // target (a ternary/short-circuit argument reconverges there).
                cur = cur.Operand as Instruction;
                continue;
            }

            if (cur.OpCode.FlowControl is FlowControl.Return or FlowControl.Throw)
            {
                // A terminal that did not consume the list (it is still live): the
                // straight-line value never reaches an access.
                return ListConsumer.Diag("the list reference reaches a return or throw without being consumed");
            }

            cur = cur.Next;
        }

        return ListConsumer.Diag("the list reference is never consumed by a member, foreach, or assignment");
    }

    /// <summary>
    /// Classify the instruction that consumes a woven list reference: a concrete
    /// <c>List&lt;T&gt;</c> member call (redirected, or a diagnostic if unsupported), a
    /// <c>foreach</c>, use through an interface the view implements or an argument the
    /// view satisfies (left as-is), or a concrete-<c>List&lt;T&gt;</c> hand-off/other
    /// escape (a diagnostic).
    /// </summary>
    private static ListConsumer ClassifyListConsumer(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction cur,
        int depth,
        int pops,
        WovenListField woven
    )
    {
        if (cur.OpCode == OpCodes.Call || cur.OpCode == OpCodes.Callvirt || cur.OpCode == OpCodes.Newobj)
        {
            if (cur.Operand is not MethodReference called)
            {
                return ListConsumer.Diag("the list is consumed by a call with no method operand");
            }

            bool isInstanceCall = called.HasThis && cur.OpCode != OpCodes.Newobj;
            int listIndexFromBottom = pops - depth; // 0 = the deepest popped value.

            if (isInstanceCall && listIndexFromBottom == 0)
            {
                // The list is the call receiver.
                TypeDefinition? declaring = called.DeclaringType?.Resolve();
                if (declaring is not null && declaring.FullName == ListOpenTypeFullName)
                {
                    if (called.Name == "GetEnumerator" && called.Parameters.Count == 0)
                    {
                        return TryForeachConsumer(module, api, method, cur, woven);
                    }

                    MethodDefinition? shimMember = FindShimMember(api, called);
                    if (shimMember is null)
                    {
                        return ListConsumer.Diag($"the List<T> member '{called.Name}' has no live-view equivalent");
                    }

                    return ListConsumer.Member(cur, MakeMemberRef(module, shimMember, woven.ElementType));
                }

                if (declaring is not null && api.ShimInterfaceClosure.Contains(declaring.FullName))
                {
                    // A call through an interface the view implements.
                    return ListConsumer.Escape();
                }

                return ListConsumer.Diag(
                    $"the list is the receiver of '{called.DeclaringType?.FullName}::{called.Name}', "
                        + "which the live view does not implement"
                );
            }

            // The list is an argument to the call.
            int parameterIndex = listIndexFromBottom - (isInstanceCall ? 1 : 0);
            if (parameterIndex < 0 || parameterIndex >= called.Parameters.Count)
            {
                return ListConsumer.Diag("the list argument position could not be resolved");
            }

            return IsShimAssignable(api, called.Parameters[parameterIndex].ParameterType)
                ? ListConsumer.Escape()
                : ListConsumer.Diag(
                    $"the list is passed to '{called.DeclaringType?.FullName}::{called.Name}' as a concrete "
                        + "List<T> parameter"
                );
        }

        TypeReference? sink = SinkTargetType(method, cur);
        if (sink is not null)
        {
            return IsShimAssignable(api, sink)
                ? ListConsumer.Escape()
                : ListConsumer.Diag("the list is stored into a concrete List<T> slot");
        }

        return ListConsumer.Diag("the list escapes to an operation the live view cannot satisfy");
    }

    /// <summary>
    /// Confirm a <c>foreach</c> shape — the struct enumerator stored straight into a
    /// local — and return the retargeted <c>GetEnumerator</c> call plus the local to
    /// retype. A non-struct enumerator (an <c>IEnumerator&lt;T&gt;</c> local) is a
    /// diagnostic: the view cannot retype it in place.
    /// </summary>
    private static ListConsumer TryForeachConsumer(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction getEnumerator,
        WovenListField woven
    )
    {
        Instruction? store = getEnumerator.Next;
        while (store is not null && store.OpCode == OpCodes.Nop)
        {
            store = store.Next;
        }

        VariableDefinition? local = store is null ? null : StoreLocal(method, store);
        if (local is null)
        {
            return ListConsumer.Diag("a foreach over the list does not store its enumerator in a local");
        }

        TypeDefinition? localType = local.VariableType.Resolve();
        if (localType is null || localType.FullName != ListEnumeratorFullName)
        {
            return ListConsumer.Diag("a foreach over the list uses a non-struct enumerator the view cannot retype");
        }
        if (!AllEnumeratorStoresAreCompatible(method, local, getEnumerator, woven.ShimGetter, null))
        {
            return ListConsumer.Diag("the list enumerator local has mixed or non-woven collection producers");
        }

        return ListConsumer.Foreach(
            getEnumerator,
            MakeMemberRef(module, api.ListGetEnumerator, woven.ElementType),
            local
        );
    }

    /// <summary>
    /// Retype a <c>foreach</c> enumerator local to the view's struct enumerator and
    /// redirect every member access on it — <c>get_Current</c>, <c>MoveNext</c>,
    /// <c>Dispose</c>, <c>Reset</c>, and the <c>constrained.</c> prefix the finally's
    /// <c>IDisposable.Dispose</c> carries — to the view's identically-named members.
    /// Keyed on the specific local so an unrelated <c>List&lt;T&gt;.Enumerator</c> in
    /// the same method is left alone.
    /// </summary>
    private static void RedirectForeachEnumerator(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        VariableDefinition local,
        WovenListField woven
    )
    {
        GenericInstanceType closedEnumerator = MakeClosedType(
            module,
            api.AcaciaScriptListEnumeratorDef,
            woven.ElementType
        );
        local.VariableType = closedEnumerator;

        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (
                (instruction.OpCode == OpCodes.Call || instruction.OpCode == OpCodes.Callvirt)
                && instruction.Operand is MethodReference called
                && called.DeclaringType?.Resolve()?.FullName == ListEnumeratorFullName
                && instruction.Previous is Instruction receiver
                && LoadsLocalAddress(receiver, local)
            )
            {
                MethodDefinition? shimMember = api.AcaciaScriptListEnumeratorDef.Methods.FirstOrDefault(m =>
                    !m.IsStatic && m.Name == called.Name && m.Parameters.Count == called.Parameters.Count
                );
                if (shimMember is null)
                {
                    throw new WeaverException(
                        $"the foreach enumerator member '{called.Name}' has no live-view equivalent in "
                            + $"{method.FullName}; the List<T> live view cannot weave this loop."
                    );
                }

                instruction.Operand = MakeMemberRef(module, shimMember, woven.ElementType);
            }
            else if (
                instruction.OpCode == OpCodes.Constrained
                && instruction.Operand is TypeReference constrained
                && constrained.Resolve()?.FullName == ListEnumeratorFullName
                && instruction.Previous is Instruction address
                && LoadsLocalAddress(address, local)
            )
            {
                instruction.Operand = closedEnumerator;
            }
        }
    }

    /// <summary>
    /// The view member matching a concrete collection member by generic signature
    /// shape. Name/arity alone is not sufficient for overloads such as
    /// <c>Remove(TKey)</c> and <c>Remove(TKey, out TValue)</c>.
    /// </summary>
    private static MethodDefinition? FindShimMember(WeaveApi api, MethodReference called) =>
        FindShimMember(api.AcaciaScriptListDef, called);

    private static MethodDefinition? FindShimMember(TypeDefinition shimType, MethodReference called) =>
        shimType.Methods.FirstOrDefault(candidate =>
            !candidate.IsStatic
            && candidate.Name == called.Name
            && candidate.GenericParameters.Count == called.GenericParameters.Count
            && candidate.Parameters.Count == called.Parameters.Count
            && candidate
                .Parameters.Select(p => SignatureShape(p.ParameterType, candidate.DeclaringType))
                .SequenceEqual(
                    called.Parameters.Select(p => SignatureShape(p.ParameterType, called.DeclaringType)),
                    System.StringComparer.Ordinal
                )
        );

    /// <summary>
    /// One concrete collection field whose compiler-generated compound-indexer
    /// temporaries may be retyped to the field's live view.
    /// </summary>
    private sealed record CompoundCollectionField(MethodDefinition ShimGetter, TypeReference[] TypeArguments);

    private sealed record CompoundCollectionLocal(VariableDefinition Local, GenericInstanceType TargetType);

    private sealed class CompoundCollectionRewrite
    {
        public List<(Instruction Load, MethodDefinition ShimGetter)> FieldLoads { get; } = new();
        public List<(Instruction Call, MethodReference Target)> Redirects { get; } = new();
        public List<CompoundCollectionLocal> Locals { get; } = new();
    }

    /// <summary>
    /// Plan the two straight-line shapes Roslyn emits for a concrete collection
    /// compound indexer. Statement/checked compounds spill the concrete collection
    /// to a local and load it once for the getter and once for the setter. Prefix and
    /// postfix increments keep the receiver on the stack with <c>dup</c>. Only those
    /// proven shapes are lifted onto the live view; an authored concrete local with
    /// a mixed producer or any other use remains a loud concrete-sink diagnostic in
    /// the ordinary collection rewrite.
    /// </summary>
    private static CompoundCollectionRewrite PlanCompoundCollectionIndexers(
        ModuleDefinition module,
        MethodDefinition method,
        Dictionary<FieldDefinition, CompoundCollectionField> fields,
        string sourceCollectionFullName,
        TypeDefinition targetCollection
    )
    {
        var rewrite = new CompoundCollectionRewrite();
        var plannedLoads = new HashSet<Instruction>();
        var plannedCalls = new HashSet<Instruction>();
        HashSet<Instruction> branchTargets = CollectBranchTargets(method);

        foreach (VariableDefinition local in method.Body.Variables)
        {
            if (
                local.VariableType is not GenericInstanceType localType
                || SafeResolve(localType)?.FullName != sourceCollectionFullName
            )
            {
                continue;
            }

            var stores = method
                .Body.Instructions.Where(instruction => ReferenceEquals(StoreLocal(method, instruction), local))
                .ToList();
            if (stores.Count == 0)
            {
                continue;
            }

            var producers = new List<(Instruction Load, CompoundCollectionField Field)>();
            bool hasWovenProducer = false;
            bool compatible = true;
            foreach (Instruction store in stores)
            {
                Instruction? producer = PreviousNonNop(store);
                if (producer?.OpCode == OpCodes.Ldfld && producer.Operand is FieldReference fieldReference)
                {
                    FieldDefinition? field = fieldReference.Resolve();
                    if (field is not null && fields.TryGetValue(field, out CompoundCollectionField? woven))
                    {
                        hasWovenProducer = true;
                        if (
                            branchTargets.Contains(store)
                            || branchTargets.Contains(producer)
                            || !SameTypeArguments(localType.GenericArguments, woven.TypeArguments)
                            || woven.ShimGetter.ReturnType.FullName
                                != MakeClosedType(module, targetCollection, woven.TypeArguments).FullName
                        )
                        {
                            compatible = false;
                            break;
                        }
                        producers.Add((producer, woven));
                        continue;
                    }
                }

                compatible = false;
                break;
            }

            if (
                !hasWovenProducer
                || !compatible
                || method.Body.Instructions.Any(instruction => LoadsLocalAddress(instruction, local))
            )
            {
                continue;
            }

            CompoundCollectionField first = producers[0].Field;
            var redirects = new List<(Instruction Call, MethodReference Target)>();
            bool sawGetter = false;
            bool sawSetter = false;
            foreach (
                Instruction load in method.Body.Instructions.Where(instruction =>
                    LoadsLocalValue(method, instruction, local)
                )
            )
            {
                if (
                    !TryPlanConcreteIndexerConsumer(
                        module,
                        method,
                        load,
                        sourceCollectionFullName,
                        targetCollection,
                        first.TypeArguments,
                        branchTargets,
                        out Instruction? call,
                        out MethodReference? target,
                        out bool isGetter
                    )
                )
                {
                    compatible = false;
                    break;
                }

                redirects.Add((call!, target!));
                sawGetter |= isGetter;
                sawSetter |= !isGetter;
            }

            if (!compatible || !sawGetter || !sawSetter)
            {
                continue;
            }

            rewrite.Locals.Add(
                new CompoundCollectionLocal(local, MakeClosedType(module, targetCollection, first.TypeArguments))
            );
            foreach ((Instruction load, CompoundCollectionField field) in producers)
            {
                if (plannedLoads.Add(load))
                {
                    rewrite.FieldLoads.Add((load, field.ShimGetter));
                }
            }
            foreach ((Instruction call, MethodReference target) in redirects)
            {
                if (plannedCalls.Add(call))
                {
                    rewrite.Redirects.Add((call, target));
                }
            }
        }

        foreach (Instruction instruction in method.Body.Instructions.ToArray())
        {
            if (
                plannedLoads.Contains(instruction)
                || instruction.OpCode != OpCodes.Ldfld
                || instruction.Operand is not FieldReference fieldReference
            )
            {
                continue;
            }

            FieldDefinition? field = fieldReference.Resolve();
            if (
                field is null
                || !fields.TryGetValue(field, out CompoundCollectionField? woven)
                || !TryPlanDuplicatedIndexerPair(
                    module,
                    method,
                    instruction,
                    sourceCollectionFullName,
                    targetCollection,
                    woven.TypeArguments,
                    branchTargets,
                    out Instruction? getter,
                    out MethodReference? getterTarget,
                    out Instruction? setter,
                    out MethodReference? setterTarget
                )
            )
            {
                continue;
            }

            plannedLoads.Add(instruction);
            rewrite.FieldLoads.Add((instruction, woven.ShimGetter));
            if (plannedCalls.Add(getter!))
            {
                rewrite.Redirects.Add((getter!, getterTarget!));
            }
            if (plannedCalls.Add(setter!))
            {
                rewrite.Redirects.Add((setter!, setterTarget!));
            }
        }

        return rewrite;
    }
}
