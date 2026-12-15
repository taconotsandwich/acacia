using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void ApplyScalarAddressRewrite(ScalarAddressRewrite rewrite)
    {
        MethodDefinition method = rewrite.Method;
        ILProcessor il = method.Body.GetILProcessor();
        var fieldReference = (FieldReference)rewrite.Address.Operand;
        var owner = new VariableDefinition(method.Module.ImportReference(fieldReference.DeclaringType));
        var scratch = new VariableDefinition(method.Module.ImportReference(rewrite.Woven.Field.FieldType));
        method.Body.Variables.Add(owner);
        method.Body.Variables.Add(scratch);
        method.Body.InitLocals = true;

        rewrite.Address.OpCode = OpCodes.Stloc;
        rewrite.Address.Operand = owner;
        InsertAfterInOrder(
            il,
            rewrite.Address,
            il.Create(OpCodes.Ldloc, owner),
            il.Create(OpCodes.Call, rewrite.Woven.Getter),
            il.Create(OpCodes.Stloc, scratch),
            il.Create(OpCodes.Ldloca, scratch)
        );

        EmitScalarWriteback(il, rewrite, owner, scratch);
    }

    private static void EmitScalarWriteback(
        ILProcessor il,
        ScalarAddressRewrite rewrite,
        VariableDefinition owner,
        VariableDefinition scratch
    )
    {
        List<FieldReference[]> paths = rewrite.Analysis.WritePaths;
        if (paths.Count == 0)
        {
            return;
        }

        var instructions = new List<Instruction>();
        if (paths.Any(path => path.Length == 0))
        {
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, scratch));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Setter));
        }
        else
        {
            var latest = new VariableDefinition(rewrite.Method.Module.ImportReference(rewrite.Woven.Field.FieldType));
            rewrite.Method.Body.Variables.Add(latest);
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Getter));
            instructions.Add(il.Create(OpCodes.Stloc, latest));
            foreach (FieldReference[] path in paths)
            {
                AppendLeafPatch(instructions, il, latest, scratch, path);
            }
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, latest));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Setter));
        }

        InsertAfterInOrder(il, rewrite.Analysis.Sink!, instructions.ToArray());
    }

    private static void ApplyArrayAddressRewrite(ArrayAddressRewrite rewrite)
    {
        MethodDefinition method = rewrite.Method;
        ILProcessor il = method.Body.GetILProcessor();
        var fieldReference = (FieldReference)rewrite.FieldLoad.Operand;
        var owner = new VariableDefinition(method.Module.ImportReference(fieldReference.DeclaringType));
        var index = new VariableDefinition(method.Module.TypeSystem.Int32);
        var scratch = new VariableDefinition(method.Module.ImportReference(rewrite.Woven.ElementType));
        method.Body.Variables.Add(owner);
        method.Body.Variables.Add(index);
        method.Body.Variables.Add(scratch);
        method.Body.InitLocals = true;

        // Keep the script receiver on the evaluation stack while the original
        // index expression runs. The ldelema site then captures index and owner
        // exactly once before materializing the native element into scratch.
        rewrite.FieldLoad.OpCode = OpCodes.Nop;
        rewrite.FieldLoad.Operand = null;
        foreach (Instruction prefix in PrefixChain(rewrite.Address))
        {
            prefix.OpCode = OpCodes.Nop;
            prefix.Operand = null;
        }
        rewrite.Address.OpCode = OpCodes.Stloc;
        rewrite.Address.Operand = index;
        InsertAfterInOrder(
            il,
            rewrite.Address,
            il.Create(OpCodes.Stloc, owner),
            il.Create(OpCodes.Ldloc, owner),
            il.Create(OpCodes.Ldloc, index),
            il.Create(OpCodes.Call, rewrite.Woven.Getter),
            il.Create(OpCodes.Stloc, scratch),
            il.Create(OpCodes.Ldloca, scratch)
        );

        EmitArrayWriteback(il, rewrite, owner, index, scratch);
    }

    private static void EmitArrayWriteback(
        ILProcessor il,
        ArrayAddressRewrite rewrite,
        VariableDefinition owner,
        VariableDefinition index,
        VariableDefinition scratch
    )
    {
        List<FieldReference[]> paths = rewrite.Analysis.WritePaths;
        if (paths.Count == 0)
        {
            return;
        }

        var instructions = new List<Instruction>();
        if (paths.Any(path => path.Length == 0))
        {
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, index));
            instructions.Add(il.Create(OpCodes.Ldloc, scratch));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Setter));
        }
        else
        {
            var latest = new VariableDefinition(rewrite.Method.Module.ImportReference(rewrite.Woven.ElementType));
            rewrite.Method.Body.Variables.Add(latest);
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, index));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Getter));
            instructions.Add(il.Create(OpCodes.Stloc, latest));
            foreach (FieldReference[] path in paths)
            {
                AppendLeafPatch(instructions, il, latest, scratch, path);
            }
            instructions.Add(il.Create(OpCodes.Ldloc, owner));
            instructions.Add(il.Create(OpCodes.Ldloc, index));
            instructions.Add(il.Create(OpCodes.Ldloc, latest));
            instructions.Add(il.Create(OpCodes.Call, rewrite.Woven.Setter));
        }

        InsertAfterInOrder(il, rewrite.Analysis.Sink!, instructions.ToArray());
    }

    private static void AppendLeafPatch(
        List<Instruction> instructions,
        ILProcessor il,
        VariableDefinition latest,
        VariableDefinition scratch,
        FieldReference[] path
    )
    {
        if (path.Length == 0)
        {
            throw new WeaverException("an empty leaf path was routed to leaf patch emission");
        }

        instructions.Add(il.Create(OpCodes.Ldloca, latest));
        for (int i = 0; i < path.Length - 1; i++)
        {
            instructions.Add(il.Create(OpCodes.Ldflda, path[i]));
        }

        instructions.Add(il.Create(OpCodes.Ldloca, scratch));
        for (int i = 0; i < path.Length - 1; i++)
        {
            instructions.Add(il.Create(OpCodes.Ldflda, path[i]));
        }
        instructions.Add(il.Create(OpCodes.Ldfld, path[^1]));
        instructions.Add(il.Create(OpCodes.Stfld, path[^1]));
    }

    private static Instruction InsertAfterInOrder(ILProcessor il, Instruction anchor, params Instruction[] instructions)
    {
        Instruction current = anchor;
        foreach (Instruction instruction in instructions)
        {
            il.InsertAfter(current, instruction);
            current = instruction;
        }
        return current;
    }

    private static void RewriteFieldAccess(
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenField> plan,
        List<ScalarAddressRewrite> addressRewrites
    )
    {
        var rewritesByMethod = addressRewrites
            .GroupBy(rewrite => rewrite.Method)
            .ToDictionary(group => group.Key, group => group.ToList());

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();

            if (rewritesByMethod.TryGetValue(method, out List<ScalarAddressRewrite>? rewrites))
            {
                foreach (ScalarAddressRewrite rewrite in rewrites)
                {
                    ApplyScalarAddressRewrite(rewrite);
                }
            }

            // Snapshot: constructor stores insert an extra instruction, mutating
            // the live collection while we walk it.
            foreach (Instruction instruction in method.Body.Instructions.ToArray())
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

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    instruction.OpCode = OpCodes.Call;
                    instruction.Operand = woven.Getter;
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (
                        isConstructor
                        && method.DeclaringType == woven.Field.DeclaringType
                        && IsThisFieldReceiver(method, instruction)
                    )
                    {
                        // A field initializer is a serialized default, not a blob
                        // write: the blob is not attached during construction. Drop
                        // the store, discarding the value then the target reference,
                        // and keep any side effects the operand expressions had.
                        instruction.OpCode = OpCodes.Pop;
                        instruction.Operand = null;
                        il.InsertAfter(instruction, il.Create(OpCodes.Pop));
                    }
                    else
                    {
                        instruction.OpCode = OpCodes.Call;
                        instruction.Operand = woven.Setter;
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Array call-site rewrite (element/length fusion + whole-array assign)
    // ------------------------------------------------------------------

    private enum ArrayAccess
    {
        Get,
        Set,
        Length,
        Address,

        /// <summary>The whole array handed on as an <c>IReadOnlyList&lt;T&gt;</c> argument.</summary>
        Snapshot,
    }

    /// <summary>
    /// Rewrite every woven array field's element loads/stores, length reads, and
    /// whole-array assignments to the per-field forwarders. Element and length
    /// access is a fused pair — a <c>ldfld arr</c> that pushes the array reference
    /// and a later <c>ldelem</c>/<c>stelem</c>/<c>ldlen</c> that consumes it — found
    /// by simulating the stack forward from the <c>ldfld</c> to the instruction that
    /// pops the array slot. The <c>ldfld</c> becomes a <c>nop</c> (leaving its object
    /// reference as the forwarder-call receiver) and the consumer becomes the
    /// forwarder call, so nested and cross-instance accesses stay correct. A
    /// whole-array <c>stfld</c> becomes the set-all forwarder (or is dropped in a
    /// constructor, like a scalar field initializer). On a <c>[Reference]</c>
    /// implementer, the whole array passed as an <c>IReadOnlyList&lt;T&gt;</c> argument
    /// (a tree codec reading it) becomes a call to the per-field snapshot getter,
    /// which keeps a null field null. Proven bounded
    /// <c>ldelema</c> regions are reserved and lowered before this pass; any other
    /// shape — the whole array escaping or the reference living across control flow
    /// — is a loud, actionable error naming the type, field, method, and IL offset.
    /// </summary>
    private static void RewriteArrayFieldAccess(
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenArrayField> arrayPlan,
        List<ArrayAddressRewrite> addressRewrites
    )
    {
        if (arrayPlan.Count == 0)
        {
            return;
        }

        var escapes = new List<string>();
        var rewritesByMethod = addressRewrites
            .GroupBy(rewrite => rewrite.Method)
            .ToDictionary(group => group.Key, group => group.ToList());

        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            HashSet<Instruction> branchTargets = CollectBranchTargets(method);

            if (rewritesByMethod.TryGetValue(method, out List<ArrayAddressRewrite>? rewrites))
            {
                foreach (ArrayAddressRewrite rewrite in rewrites)
                {
                    ApplyArrayAddressRewrite(rewrite);
                }
            }

            var fusions = new List<(Instruction Ldfld, Instruction Consumer, MethodReference Target)>();
            var setAlls = new List<(Instruction Stfld, MethodReference Target)>();
            var snapshots = new List<(Instruction Ldfld, MethodReference Target)>();
            var ctorDrops = new List<Instruction>();

            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? definition = fieldReference.Resolve();
                if (definition is null || !arrayPlan.TryGetValue(definition, out WovenArrayField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    (Instruction? consumer, ArrayAccess access) = FindArrayConsumer(
                        method,
                        instruction,
                        branchTargets,
                        escapes,
                        woven
                    );
                    if (consumer is not null && access == ArrayAccess.Snapshot)
                    {
                        snapshots.Add((instruction, woven.Snapshot!));
                    }
                    else if (consumer is not null)
                    {
                        MethodReference target = access switch
                        {
                            ArrayAccess.Get => woven.Getter,
                            ArrayAccess.Set => woven.Setter,
                            ArrayAccess.Length => woven.Length,
                            _ => throw new WeaverException(
                                $"an array address rewrite for '{woven.Field.FullName}' was not reserved"
                            ),
                        };
                        fusions.Add((instruction, consumer, target));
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
                    escapes.Add(
                        EscapeMessage(
                            woven,
                            method,
                            instruction,
                            "the array field is taken by managed address (ldflda)"
                        )
                    );
                }
            }

            // Apply after collecting: the in-place opcode swaps do not disturb the
            // instruction stream the simulation ran over; only the constructor drop
            // inserts (a trailing Pop), which is safe once collection is done.
            foreach ((Instruction ldfld, Instruction consumer, MethodReference target) in fusions)
            {
                ldfld.OpCode = OpCodes.Nop;
                ldfld.Operand = null;
                consumer.OpCode = OpCodes.Call;
                consumer.Operand = target;
            }

            foreach ((Instruction ldfld, MethodReference target) in snapshots)
            {
                // The getter takes the same receiver the ldfld popped and pushes the array.
                ldfld.OpCode = OpCodes.Call;
                ldfld.Operand = target;
            }

            foreach ((Instruction stfld, MethodReference target) in setAlls)
            {
                stfld.OpCode = OpCodes.Call;
                stfld.Operand = target;
            }

            foreach (Instruction stfld in ctorDrops)
            {
                // A field initializer is a serialized default, not a native write:
                // the storage is not attached during construction. Drop the store,
                // discarding the value then the target reference.
                stfld.OpCode = OpCodes.Pop;
                stfld.Operand = null;
                il.InsertAfter(stfld, il.Create(OpCodes.Pop));
            }
        }

        if (escapes.Count > 0)
        {
            throw new WeaverException(
                "a woven serialized array field is used in a shape the element-level rewrite cannot weave: "
                    + "the whole array reference escapes, an element is taken by address, or the reference lives "
                    + "across control flow. Read or assign individual elements, use a bounded value-element "
                    + "read/modify/write, read the array's Length, replace the whole array (arr = new T[n]), or on a "
                    + "[Reference] "
                    + "implementer pass the whole array as an IReadOnlyList<T> argument. "
                    + "Sites:\n"
                    + string.Join("\n", escapes)
            );
        }
    }

    /// <summary>
    /// Walk forward from a <c>ldfld arr</c> to the instruction that consumes the
    /// pushed array reference, simulating stack depth. Returns the consuming
    /// <c>ldelem</c>/<c>stelem</c>/<c>ldlen</c> and which access it is; on any other
    /// shape it records a loud escape and returns a null consumer.
    /// </summary>
    private static (Instruction? Consumer, ArrayAccess Access) FindArrayConsumer(
        MethodDefinition method,
        Instruction ldfld,
        HashSet<Instruction> branchTargets,
        List<string> escapes,
        WovenArrayField woven
    )
    {
        // Depth measured from just after the ldfld, where the array is the sole
        // tracked item at slot 0 (depth 1). It is consumed by the instruction whose
        // pops reach back through that slot (post-pop depth < 1).
        const int guardDepth = 1;
        int depth = guardDepth;

        for (Instruction? cur = ldfld.Next; cur is not null; cur = cur.Next)
        {
            if (branchTargets.Contains(cur))
            {
                escapes.Add(
                    EscapeMessage(woven, method, cur, "the array reference reaches a branch target while live")
                );
                return (null, default);
            }

            (int pops, int pushes) = StackDelta(cur);
            if (pops == PopAllSentinel)
            {
                escapes.Add(
                    EscapeMessage(woven, method, cur, "the array reference is cleared by a stack-emptying instruction")
                );
                return (null, default);
            }

            if (depth - pops < guardDepth)
            {
                // cur pops the array's slot; it must be an element/length op with the
                // array as its (deepest) array operand.
                if (IsLdelem(cur.OpCode) && depth == guardDepth + 1)
                {
                    return (cur, ArrayAccess.Get);
                }

                if (IsStelem(cur.OpCode) && depth == guardDepth + 2)
                {
                    return (cur, ArrayAccess.Set);
                }

                if (cur.OpCode == OpCodes.Ldlen && depth == guardDepth)
                {
                    return (cur, ArrayAccess.Length);
                }

                if (cur.OpCode == OpCodes.Ldelema && depth == guardDepth + 1)
                {
                    return (cur, ArrayAccess.Address);
                }

                if (woven.Snapshot is not null && IsReadOnlyListArgument(cur, pops, depth, woven.ElementType))
                {
                    return (cur, ArrayAccess.Snapshot);
                }

                escapes.Add(
                    EscapeMessage(woven, method, cur, "the whole array reference escapes to a non-element operation")
                );
                return (null, default);
            }

            if (IsFlowBreak(cur.OpCode))
            {
                escapes.Add(EscapeMessage(woven, method, cur, "the array reference is live across control flow"));
                return (null, default);
            }

            depth += pushes - pops;
        }

        escapes.Add(
            EscapeMessage(woven, method, ldfld, "the array reference is never consumed by an element or length access")
        );
        return (null, default);
    }

    /// <summary>
    /// Whether <paramref name="consumer"/> takes the tracked array as an argument whose
    /// parameter is exactly <c>IReadOnlyList&lt;T&gt;</c> over the array's element type.
    /// The array sits <paramref name="depth"/> items from the top of the
    /// <paramref name="pops"/> the call takes, after the receiver of an instance call.
    /// </summary>
    private static bool IsReadOnlyListArgument(Instruction consumer, int pops, int depth, TypeReference elementType)
    {
        if (
            consumer.OpCode.Code is not (Code.Call or Code.Callvirt or Code.Newobj)
            || consumer.Operand is not MethodReference called
        )
        {
            return false;
        }

        int parameter = pops - depth - (called.HasThis && consumer.OpCode.Code != Code.Newobj ? 1 : 0);
        return parameter >= 0
            && parameter < called.Parameters.Count
            && called.Parameters[parameter].ParameterType is GenericInstanceType list
            && list.ElementType.FullName == "System.Collections.Generic.IReadOnlyList`1"
            && list.GenericArguments[0].FullName == elementType.FullName;
    }

    private static string EscapeMessage(
        WovenArrayField woven,
        MethodDefinition method,
        Instruction at,
        string reason
    ) =>
        $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (array): {reason} in "
        + $"{method.FullName} at IL_{at.Offset:x4}";

    // ------------------------------------------------------------------
    // List call-site rewrite (shim getter + member/foreach redirect)
    // ------------------------------------------------------------------

    /// <summary>How a woven <c>List&lt;T&gt;</c> load's single consumer is handled.</summary>
    private enum ListConsumerKind
    {
        /// <summary>A concrete <c>List&lt;T&gt;</c> member call redirected to the live view.</summary>
        Member,

        /// <summary>A <c>foreach</c>: the struct-enumerator call, local, and members retyped.</summary>
        Foreach,

        /// <summary>
        /// Use as an interface the live view implements (LINQ, <c>IList&lt;T&gt;</c>, …): left as-is.
        /// </summary>
        Escape,

        /// <summary>A shape the live view cannot weave: a loud, actionable diagnostic.</summary>
        Diagnostic,
    }

    private readonly struct ListConsumer
    {
        private ListConsumer(
            ListConsumerKind kind,
            Instruction? consumer,
            MethodReference? target,
            VariableDefinition? enumeratorLocal,
            string? diagnostic
        )
        {
            Kind = kind;
            Consumer = consumer;
            Target = target;
            EnumeratorLocal = enumeratorLocal;
            Diagnostic = diagnostic;
        }

        public ListConsumerKind Kind { get; }
        public Instruction? Consumer { get; }
        public MethodReference? Target { get; }
        public VariableDefinition? EnumeratorLocal { get; }
        public string? Diagnostic { get; }

        public static ListConsumer Member(Instruction consumer, MethodReference target) =>
            new(ListConsumerKind.Member, consumer, target, null, null);

        public static ListConsumer Foreach(Instruction consumer, MethodReference target, VariableDefinition local) =>
            new(ListConsumerKind.Foreach, consumer, target, local, null);

        public static ListConsumer Escape() => new(ListConsumerKind.Escape, null, null, null, null);

        public static ListConsumer Diag(string reason) => new(ListConsumerKind.Diagnostic, null, null, null, reason);
    }

    /// <summary>
    /// Rewrite every woven <c>List&lt;T&gt;</c> field's access onto the live
    /// <c>AcaciaScriptList&lt;T&gt;</c> view. Each <c>ldfld</c> becomes a call to the
    /// per-field shim getter; the single instruction that consumes the pushed
    /// reference — found by simulating the stack forward from the load — decides the
    /// rest: a concrete <c>List&lt;T&gt;</c> member call has its token redirected to
    /// the identically-signatured view member; a <c>foreach</c> also retypes the
    /// struct-enumerator local and redirects its members; use as any interface the
    /// view implements (LINQ over <c>IEnumerable&lt;T&gt;</c>, an <c>IList&lt;T&gt;</c>
    /// sink) is left untouched because the view <em>is</em> that interface. A
    /// whole-list <c>stfld</c> becomes the set-all forwarder (or is dropped in a
    /// constructor, like a field initializer). An unsupported member, a hand-off to a
    /// concrete <c>List&lt;T&gt;</c> sink, or an <c>ldflda</c> is a loud, actionable
    /// error naming the type, field, method, and IL offset.
    /// </summary>
}
