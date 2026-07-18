using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static LiveCollectionUse AnalyzeDictionaryLoad(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction load,
        WovenDictionaryField woven)
    {
        (Instruction? consumer, int depth, int pops, string? diagnostic) = FindCollectionConsumer(load);
        if (consumer is null)
        {
            return new LiveCollectionUse { Diagnostic = diagnostic };
        }

        var use = new LiveCollectionUse();
        if (consumer.OpCode == OpCodes.Call || consumer.OpCode == OpCodes.Callvirt ||
            consumer.OpCode == OpCodes.Newobj)
        {
            if (consumer.Operand is not MethodReference called)
            {
                use.Diagnostic = "the dictionary is consumed by a call with no method operand";
                return use;
            }

            bool isInstance = called.HasThis && consumer.OpCode != OpCodes.Newobj;
            int indexFromBottom = pops - depth;
            if (isInstance && indexFromBottom == 0)
            {
                TypeDefinition? declaring = SafeResolve(called.DeclaringType);
                if (declaring?.FullName == DictionaryOpenTypeFullName)
                {
                    if (called.Name == "GetEnumerator" && called.Parameters.Count == 0)
                    {
                        AddForeachRewrite(
                            module,
                            method,
                            consumer,
                            DictionaryEnumeratorFullName,
                            api.DictionaryGetEnumerator,
                            api.AcaciaScriptDictionaryEnumeratorDef,
                            woven.ShimGetter,
                            null,
                            new[] { woven.KeyType, woven.ValueType },
                            use,
                            "dictionary");
                        return use;
                    }

                    if ((called.Name == "get_Keys" || called.Name == "get_Values") &&
                        called.Parameters.Count == 0)
                    {
                        DictionaryProjection projection = called.Name == "get_Keys"
                            ? DictionaryProjection.Keys
                            : DictionaryProjection.Values;
                        MethodDefinition? target = FindShimMember(api.AcaciaScriptDictionaryDef, called);
                        if (target is null)
                        {
                            use.Diagnostic = $"the Dictionary<TKey,TValue> member '{called.Name}' has no live-view equivalent";
                            return use;
                        }
                        use.Redirects.Add((
                            consumer,
                            MakeMemberRef(module, target, woven.KeyType, woven.ValueType)));
                        AnalyzeDictionaryProjection(
                            module, api, method, consumer, woven, projection, use);
                        return use;
                    }

                    MethodDefinition? member = FindShimMember(api.AcaciaScriptDictionaryDef, called);
                    if (member is null)
                    {
                        use.Diagnostic =
                            $"the Dictionary<TKey,TValue> member '{called.Name}' with signature " +
                            $"'{called.FullName}' has no live-view equivalent";
                        return use;
                    }
                    use.Redirects.Add((
                        consumer,
                        MakeMemberRef(module, member, woven.KeyType, woven.ValueType)));
                    return use;
                }

                if (declaring is not null &&
                    api.DictionaryShimInterfaceClosure.Contains(declaring.FullName))
                {
                    return use;
                }

                use.Diagnostic =
                    $"the dictionary is the receiver of '{called.DeclaringType?.FullName}::{called.Name}', " +
                    "which the live view does not implement";
                return use;
            }

            int parameterIndex = indexFromBottom - (isInstance ? 1 : 0);
            if (called.DeclaringType.FullName == CollectionsMarshalFullName)
            {
                use.Diagnostic =
                    $"CollectionsMarshal::{called.Name} requests a managed ref into Dictionary storage";
                return use;
            }
            if (parameterIndex < 0 || parameterIndex >= called.Parameters.Count)
            {
                use.Diagnostic = "the dictionary argument position could not be resolved";
                return use;
            }

            if (!IsLiveViewAssignable(
                called.Parameters[parameterIndex].ParameterType,
                DictionaryOpenTypeFullName,
                api.DictionaryShimInterfaceClosure))
            {
                use.Diagnostic =
                    $"the dictionary is passed to '{called.DeclaringType?.FullName}::{called.Name}' as a " +
                    "concrete Dictionary<TKey,TValue> parameter";
            }
            return use;
        }

        TypeReference? sink = SinkTargetType(method, consumer);
        if (sink is null || !IsLiveViewAssignable(
            sink, DictionaryOpenTypeFullName, api.DictionaryShimInterfaceClosure))
        {
            use.Diagnostic = sink is null
                ? "the dictionary escapes to an operation the live view cannot satisfy"
                : "the dictionary is stored into a concrete Dictionary<TKey,TValue> slot";
        }
        return use;
    }

    private static void AnalyzeDictionaryProjection(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction projectionCall,
        WovenDictionaryField woven,
        DictionaryProjection projection,
        LiveCollectionUse use)
    {
        (Instruction? consumer, int depth, int pops, string? diagnostic) =
            FindCollectionConsumer(projectionCall);
        if (consumer is null)
        {
            use.Diagnostic = diagnostic;
            return;
        }

        TypeDefinition targetView;
        TypeDefinition targetEnumerator;
        MethodDefinition targetGetEnumerator;
        HashSet<string> interfaceClosure;
        string sourceViewName;
        string sourceEnumeratorName;
        string label;
        if (projection == DictionaryProjection.Keys)
        {
            sourceViewName = DictionaryKeyCollectionFullName;
            sourceEnumeratorName = DictionaryKeyEnumeratorFullName;
            targetView = api.AcaciaScriptDictionaryKeyCollectionDef;
            targetEnumerator = api.AcaciaScriptDictionaryKeyEnumeratorDef;
            targetGetEnumerator = api.DictionaryKeyGetEnumerator;
            interfaceClosure = api.DictionaryKeyInterfaceClosure;
            label = "Keys";
        }
        else
        {
            sourceViewName = DictionaryValueCollectionFullName;
            sourceEnumeratorName = DictionaryValueEnumeratorFullName;
            targetView = api.AcaciaScriptDictionaryValueCollectionDef;
            targetEnumerator = api.AcaciaScriptDictionaryValueEnumeratorDef;
            targetGetEnumerator = api.DictionaryValueGetEnumerator;
            interfaceClosure = api.DictionaryValueInterfaceClosure;
            label = "Values";
        }
        if (consumer.OpCode == OpCodes.Call || consumer.OpCode == OpCodes.Callvirt ||
            consumer.OpCode == OpCodes.Newobj)
        {
            if (consumer.Operand is not MethodReference called)
            {
                use.Diagnostic = $"the dictionary {label} view is consumed by a call with no method operand";
                return;
            }

            bool isInstance = called.HasThis && consumer.OpCode != OpCodes.Newobj;
            int indexFromBottom = pops - depth;
            if (isInstance && indexFromBottom == 0)
            {
                TypeDefinition? declaring = SafeResolve(called.DeclaringType);
                if (declaring?.FullName == sourceViewName)
                {
                    if (called.Name == "GetEnumerator" && called.Parameters.Count == 0)
                    {
                        AddForeachRewrite(
                            module,
                            method,
                            consumer,
                            sourceEnumeratorName,
                            targetGetEnumerator,
                            targetEnumerator,
                            woven.ShimGetter,
                            projection == DictionaryProjection.Keys ? "get_Keys" : "get_Values",
                            new[] { woven.KeyType, woven.ValueType },
                            use,
                            $"dictionary {label}");
                        return;
                    }

                    MethodDefinition? member = FindShimMember(targetView, called);
                    if (member is null)
                    {
                        use.Diagnostic =
                            $"the Dictionary<TKey,TValue>.{label} member '{called.Name}' with signature " +
                            $"'{called.FullName}' has no live-view equivalent";
                        return;
                    }
                    use.Redirects.Add((
                        consumer,
                        MakeMemberRef(module, member, woven.KeyType, woven.ValueType)));
                    return;
                }

                if (declaring is not null && interfaceClosure.Contains(declaring.FullName))
                {
                    return;
                }

                use.Diagnostic =
                    $"the dictionary {label} view is the receiver of " +
                    $"'{called.DeclaringType?.FullName}::{called.Name}', which the live view does not implement";
                return;
            }

            int parameterIndex = indexFromBottom - (isInstance ? 1 : 0);
            if (parameterIndex < 0 || parameterIndex >= called.Parameters.Count)
            {
                use.Diagnostic = $"the dictionary {label} argument position could not be resolved";
                return;
            }
            if (!IsLiveViewAssignable(
                called.Parameters[parameterIndex].ParameterType, sourceViewName, interfaceClosure))
            {
                use.Diagnostic =
                    $"the dictionary {label} view is passed to " +
                    $"'{called.DeclaringType?.FullName}::{called.Name}' as a concrete {label} collection";
            }
            return;
        }

        TypeReference? sink = SinkTargetType(method, consumer);
        VariableDefinition? local = StoreLocal(method, consumer);
        if (local is not null && SafeResolve(local.VariableType)?.FullName == sourceViewName)
        {
            if (!use.ViewLocals.Any(item => ReferenceEquals(item.Local, local)))
            {
                string projectionMethodName = projection == DictionaryProjection.Keys
                    ? "get_Keys"
                    : "get_Values";
                if (!AllProjectionViewStoresAreCompatible(
                    method, local, projectionMethodName, woven.ShimGetter))
                {
                    use.Diagnostic =
                        $"the dictionary {label} local has mixed or non-woven projection producers";
                    return;
                }
                use.ViewLocals.Add(new ViewLocalRetype(
                    local, targetView, new[] { woven.KeyType, woven.ValueType }));
                for (Instruction? current = consumer.Next; current is not null; current = current.Next)
                {
                    if (!LoadsLocalValue(method, current, local))
                    {
                        continue;
                    }
                    AnalyzeDictionaryProjection(
                        module, api, method, current, woven, projection, use);
                    if (use.Diagnostic is not null)
                    {
                        return;
                    }
                }
            }
            return;
        }
        if (sink is null || !IsLiveViewAssignable(sink, sourceViewName, interfaceClosure))
        {
            use.Diagnostic = sink is null
                ? $"the dictionary {label} view escapes to an operation the live view cannot satisfy"
                : $"the dictionary {label} view is stored into a concrete {label} collection slot";
        }
    }

    private static (Instruction? Consumer, int Depth, int Pops, string? Diagnostic)
        FindCollectionConsumer(Instruction producer)
    {
        const int guardDepth = 1;
        int depth = guardDepth;
        var visited = new HashSet<Instruction>();
        for (Instruction? current = producer.Next; current is not null;)
        {
            if (!visited.Add(current))
            {
                return (null, 0, 0, "the collection reference flows through a cycle before it is consumed");
            }
            if (current.OpCode.Code is Code.Leave or Code.Leave_S)
            {
                return (null, 0, 0, "the collection reference is live across a protected-region exit (leave)");
            }

            (int pops, int pushes) = StackDelta(current);
            if (pops == PopAllSentinel)
            {
                return (null, 0, 0, "the collection reference is cleared by a stack-emptying instruction");
            }
            if (depth - pops < guardDepth)
            {
                return (current, depth, pops, null);
            }
            depth += pushes - pops;

            if (current.OpCode.FlowControl == FlowControl.Branch)
            {
                current = current.Operand as Instruction;
                continue;
            }
            if (current.OpCode.FlowControl is FlowControl.Return or FlowControl.Throw)
            {
                return (null, 0, 0, "the collection reference reaches a return or throw without being consumed");
            }
            current = current.Next;
        }
        return (null, 0, 0, "the collection reference is never consumed");
    }

    private static void AddForeachRewrite(
        ModuleDefinition module,
        MethodDefinition method,
        Instruction getEnumerator,
        string sourceEnumeratorFullName,
        MethodDefinition targetGetEnumerator,
        TypeDefinition targetEnumerator,
        MethodDefinition shimGetter,
        string? projectionMethodName,
        TypeReference[] typeArguments,
        LiveCollectionUse use,
        string label)
    {
        Instruction? store = getEnumerator.Next;
        while (store is not null && store.OpCode == OpCodes.Nop)
        {
            store = store.Next;
        }
        VariableDefinition? local = store is null ? null : StoreLocal(method, store);
        if (local is null || SafeResolve(local.VariableType)?.FullName != sourceEnumeratorFullName)
        {
            use.Diagnostic = $"a foreach over the {label} does not use its expected struct enumerator local";
            return;
        }
        if (!AllEnumeratorStoresAreCompatible(
            method, local, getEnumerator, shimGetter, projectionMethodName))
        {
            use.Diagnostic =
                $"the {label} enumerator local has mixed or non-woven collection producers";
            return;
        }

        use.Redirects.Add((getEnumerator, MakeMemberRef(module, targetGetEnumerator, typeArguments)));
        use.Enumerators.Add(new EnumeratorRetype(
            local, sourceEnumeratorFullName, targetEnumerator, typeArguments));
    }

    private static bool AllEnumeratorStoresAreCompatible(
        MethodDefinition method,
        VariableDefinition local,
        Instruction initialGetEnumerator,
        MethodDefinition shimGetter,
        string? projectionMethodName)
    {
        if (initialGetEnumerator.Operand is not MethodReference initialCall)
        {
            return false;
        }
        string? sourceCollection = SafeResolve(initialCall.DeclaringType)?.FullName;
        if (sourceCollection is null)
        {
            return false;
        }

        HashSet<Instruction> branchTargets = CollectBranchTargets(method);
        bool found = false;
        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (!ReferenceEquals(StoreLocal(method, instruction), local))
            {
                continue;
            }
            found = true;
            if (branchTargets.Contains(instruction))
            {
                return false;
            }
            Instruction? producer = PreviousNonNop(instruction);
            if (producer?.Operand is not MethodReference getEnumerator ||
                (producer.OpCode != OpCodes.Call && producer.OpCode != OpCodes.Callvirt) ||
                getEnumerator.Name != "GetEnumerator" ||
                getEnumerator.Parameters.Count != 0 ||
                SafeResolve(getEnumerator.DeclaringType)?.FullName != sourceCollection)
            {
                return false;
            }
            if (branchTargets.Contains(producer))
            {
                return false;
            }

            producer = PreviousNonNop(producer);
            if (projectionMethodName is not null)
            {
                if (producer?.Operand is not MethodReference projection ||
                    (producer.OpCode != OpCodes.Call && producer.OpCode != OpCodes.Callvirt) ||
                    projection.Name != projectionMethodName ||
                    projection.Parameters.Count != 0 ||
                    SafeResolve(projection.DeclaringType)?.FullName != DictionaryOpenTypeFullName)
                {
                    return false;
                }
                if (branchTargets.Contains(producer))
                {
                    return false;
                }
                producer = PreviousNonNop(producer);
            }

            if (producer is null || branchTargets.Contains(producer) ||
                !IsCompatibleWovenFieldLoad(producer, shimGetter))
            {
                return false;
            }
        }
        return found;
    }

    private static bool AllProjectionViewStoresAreCompatible(
        MethodDefinition method,
        VariableDefinition local,
        string projectionMethodName,
        MethodDefinition shimGetter)
    {
        HashSet<Instruction> branchTargets = CollectBranchTargets(method);
        bool found = false;
        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (!ReferenceEquals(StoreLocal(method, instruction), local))
            {
                continue;
            }
            found = true;
            if (branchTargets.Contains(instruction))
            {
                return false;
            }
            Instruction? projectionInstruction = PreviousNonNop(instruction);
            if (projectionInstruction?.Operand is not MethodReference projection ||
                (projectionInstruction.OpCode != OpCodes.Call &&
                    projectionInstruction.OpCode != OpCodes.Callvirt) ||
                projection.Name != projectionMethodName ||
                projection.Parameters.Count != 0 ||
                SafeResolve(projection.DeclaringType)?.FullName != DictionaryOpenTypeFullName ||
                branchTargets.Contains(projectionInstruction))
            {
                return false;
            }
            Instruction? fieldLoad = PreviousNonNop(projectionInstruction);
            if (fieldLoad is null || branchTargets.Contains(fieldLoad) ||
                !IsCompatibleWovenFieldLoad(fieldLoad, shimGetter))
            {
                return false;
            }
        }
        return found;
    }

    private static bool IsCompatibleWovenFieldLoad(
        Instruction? instruction, MethodDefinition expectedShimGetter)
    {
        if (instruction?.OpCode != OpCodes.Ldfld ||
            instruction.Operand is not FieldReference reference)
        {
            return false;
        }
        FieldDefinition? field = reference.Resolve();
        if (field is null)
        {
            return false;
        }
        string expectedReturn = expectedShimGetter.ReturnType.FullName;
        string expectedPrefix = $"<{field.Name}>k__";
        return field.DeclaringType.Methods.Any(method =>
            method.Name.StartsWith(expectedPrefix, StringComparison.Ordinal) &&
            method.Name.EndsWith("Shim", StringComparison.Ordinal) &&
            method.ReturnType.FullName == expectedReturn);
    }

}
