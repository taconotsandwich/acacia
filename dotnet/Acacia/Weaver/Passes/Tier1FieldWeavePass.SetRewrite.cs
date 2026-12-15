using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static Instruction? PreviousNonNop(Instruction instruction)
    {
        Instruction? previous = instruction.Previous;
        while (previous is not null && previous.OpCode == OpCodes.Nop)
        {
            previous = previous.Previous;
        }
        return previous;
    }

    private static void RedirectCollectionEnumerator(
        ModuleDefinition module,
        MethodDefinition method,
        EnumeratorRetype retype
    )
    {
        GenericInstanceType closed = MakeClosedType(module, retype.TargetEnumerator, retype.TypeArguments);
        retype.Local.VariableType = closed;

        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (
                (instruction.OpCode == OpCodes.Call || instruction.OpCode == OpCodes.Callvirt)
                && instruction.Operand is MethodReference called
                && SafeResolve(called.DeclaringType)?.FullName == retype.SourceEnumeratorFullName
                && instruction.Previous is Instruction receiver
                && LoadsLocalAddress(receiver, retype.Local)
            )
            {
                MethodDefinition? member = FindShimMember(retype.TargetEnumerator, called);
                if (member is null)
                {
                    throw new WeaverException(
                        $"the foreach enumerator member '{called.FullName}' has no matching live-view "
                            + $"equivalent in {method.FullName}."
                    );
                }
                instruction.Operand = MakeMemberRef(module, member, retype.TypeArguments);
            }
            else if (
                instruction.OpCode == OpCodes.Constrained
                && instruction.Operand is TypeReference constrained
                && SafeResolve(constrained)?.FullName == retype.SourceEnumeratorFullName
                && instruction.Previous is Instruction address
                && LoadsLocalAddress(address, retype.Local)
            )
            {
                instruction.Operand = closed;
            }
        }
    }

    private static TypeDefinition? SafeResolve(TypeReference? type)
    {
        try
        {
            return type?.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }

    private static bool IsExactEngineType(TypeReference? type, string fullName)
    {
        TypeDefinition? definition = SafeResolve(type);
        return definition is not null
            && string.Equals(definition.FullName, fullName, StringComparison.Ordinal)
            && string.Equals(definition.Module.Assembly.Name.Name, EngineAssemblyName, StringComparison.Ordinal);
    }

    private static bool IsLiveViewAssignable(
        TypeReference target,
        string concreteSourceFullName,
        HashSet<string> interfaceClosure
    )
    {
        TypeDefinition? resolved = SafeResolve(target);
        if (resolved?.FullName == concreteSourceFullName)
        {
            return false;
        }
        return resolved?.IsInterface == true && interfaceClosure.Contains(resolved.FullName);
    }

    private static string DictionaryDiag(
        WovenDictionaryField woven,
        MethodDefinition method,
        Instruction at,
        string reason
    ) =>
        $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (Dictionary): {reason} in "
        + $"{method.FullName} at IL_{at.Offset:x4}";

    private static void RewriteSetFieldAccess(
        ModuleDefinition module,
        WeaveApi api,
        List<MethodDefinition> methods,
        Dictionary<FieldDefinition, WovenSetField> setPlan
    )
    {
        if (setPlan.Count == 0)
        {
            return;
        }

        var diagnostics = new List<string>();
        foreach (MethodDefinition method in methods)
        {
            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            var loads = new List<(Instruction Load, WovenSetField Woven, LiveCollectionUse Use)>();
            var stores = new List<(Instruction Store, WovenSetField Woven, bool Drop)>();

            foreach (Instruction instruction in method.Body.Instructions.ToArray())
            {
                if (instruction.Operand is not FieldReference fieldReference)
                {
                    continue;
                }

                FieldDefinition? field = fieldReference.Resolve();
                if (field is null || !setPlan.TryGetValue(field, out WovenSetField? woven))
                {
                    continue;
                }

                if (instruction.OpCode == OpCodes.Ldfld)
                {
                    LiveCollectionUse use = AnalyzeSetLoad(module, api, method, instruction, woven);
                    if (use.Diagnostic is not null)
                    {
                        diagnostics.Add(SetDiag(woven, method, instruction, use.Diagnostic));
                    }
                    else
                    {
                        loads.Add((instruction, woven, use));
                    }
                }
                else if (instruction.OpCode == OpCodes.Stfld)
                {
                    if (AssignedByDirectUnsupportedComparerConstruction(instruction, HashSetOpenTypeFullName))
                    {
                        diagnostics.Add(
                            SetDiag(
                                woven,
                                method,
                                instruction,
                                "an assigned HashSet<T> is constructed with a custom comparer"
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
                        SetDiag(woven, method, instruction, "the set field is taken by managed address (ldflda)")
                    );
                }
            }

            foreach ((Instruction load, WovenSetField woven, LiveCollectionUse use) in loads)
            {
                load.OpCode = OpCodes.Call;
                load.Operand = woven.ShimGetter;
                foreach ((Instruction consumer, MethodReference target) in use.Redirects)
                {
                    consumer.Operand = target;
                }
                foreach (EnumeratorRetype enumerator in use.Enumerators)
                {
                    RedirectCollectionEnumerator(module, method, enumerator);
                }
            }

            foreach ((Instruction store, WovenSetField woven, bool drop) in stores)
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
                "a woven serialized HashSet<T> field is used in a shape the live-view rewrite cannot weave. "
                    + "Supported set members, foreach, whole-field assignment, and interface/LINQ uses remain "
                    + "live. Custom comparers, concrete HashSet<T> sinks, and unsupported concrete members are "
                    + "not supported. Sites:\n"
                    + string.Join("\n", diagnostics)
            );
        }
    }

    private static LiveCollectionUse AnalyzeSetLoad(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        Instruction load,
        WovenSetField woven
    )
    {
        (Instruction? consumer, int depth, int pops, string? diagnostic) = FindCollectionConsumer(load);
        if (consumer is null)
        {
            return new LiveCollectionUse { Diagnostic = diagnostic };
        }

        var use = new LiveCollectionUse();
        if (consumer.OpCode == OpCodes.Call || consumer.OpCode == OpCodes.Callvirt || consumer.OpCode == OpCodes.Newobj)
        {
            if (consumer.Operand is not MethodReference called)
            {
                use.Diagnostic = "the set is consumed by a call with no method operand";
                return use;
            }

            bool isInstance = called.HasThis && consumer.OpCode != OpCodes.Newobj;
            int indexFromBottom = pops - depth;
            if (isInstance && indexFromBottom == 0)
            {
                TypeDefinition? declaring = SafeResolve(called.DeclaringType);
                if (declaring?.FullName == HashSetOpenTypeFullName)
                {
                    if (called.Name == "GetEnumerator" && called.Parameters.Count == 0)
                    {
                        AddForeachRewrite(
                            module,
                            method,
                            consumer,
                            HashSetEnumeratorFullName,
                            api.HashSetGetEnumerator,
                            api.AcaciaScriptHashSetEnumeratorDef,
                            woven.ShimGetter,
                            null,
                            new[] { woven.ElementType },
                            use,
                            "set"
                        );
                        return use;
                    }

                    MethodDefinition? member = FindShimMember(api.AcaciaScriptHashSetDef, called);
                    if (member is null)
                    {
                        use.Diagnostic =
                            $"the HashSet<T> member '{called.Name}' with signature '{called.FullName}' "
                            + "has no live-view equivalent";
                        return use;
                    }
                    use.Redirects.Add((consumer, MakeMemberRef(module, member, woven.ElementType)));
                    return use;
                }

                if (declaring is not null && api.HashSetShimInterfaceClosure.Contains(declaring.FullName))
                {
                    return use;
                }

                use.Diagnostic =
                    $"the set is the receiver of '{called.DeclaringType?.FullName}::{called.Name}', "
                    + "which the live view does not implement";
                return use;
            }

            int parameterIndex = indexFromBottom - (isInstance ? 1 : 0);
            if (parameterIndex < 0 || parameterIndex >= called.Parameters.Count)
            {
                use.Diagnostic = "the set argument position could not be resolved";
                return use;
            }
            if (
                !IsLiveViewAssignable(
                    called.Parameters[parameterIndex].ParameterType,
                    HashSetOpenTypeFullName,
                    api.HashSetShimInterfaceClosure
                )
            )
            {
                use.Diagnostic =
                    $"the set is passed to '{called.DeclaringType?.FullName}::{called.Name}' as a concrete "
                    + "HashSet<T> parameter";
            }
            return use;
        }

        TypeReference? sink = SinkTargetType(method, consumer);
        if (sink is null || !IsLiveViewAssignable(sink, HashSetOpenTypeFullName, api.HashSetShimInterfaceClosure))
        {
            use.Diagnostic = sink is null
                ? "the set escapes to an operation the live view cannot satisfy"
                : "the set is stored into a concrete HashSet<T> slot";
        }
        return use;
    }

    private static bool AssignedByDirectUnsupportedComparerConstruction(Instruction store, string collectionFullName)
    {
        Instruction? producer = store.Previous;
        while (producer is not null && producer.OpCode == OpCodes.Nop)
        {
            producer = producer.Previous;
        }
        if (
            producer?.OpCode != OpCodes.Newobj
            || producer.Operand is not MethodReference ctor
            || SafeResolve(ctor.DeclaringType)?.FullName != collectionFullName
            || !ctor.Parameters.Any(parameter => IsEqualityComparerType(parameter.ParameterType))
        )
        {
            return false;
        }

        Instruction? comparerProducer = producer.Previous;
        while (comparerProducer is not null && comparerProducer.OpCode == OpCodes.Nop)
        {
            comparerProducer = comparerProducer.Previous;
        }
        return !IsAllowedComparerProducer(comparerProducer);
    }

    private static bool IsAllowedComparerProducer(Instruction? producer)
    {
        if (producer is null || producer.OpCode == OpCodes.Ldnull)
        {
            return true;
        }
        if (
            (producer.OpCode == OpCodes.Call || producer.OpCode == OpCodes.Callvirt)
            && producer.Operand is MethodReference method
        )
        {
            string declaring = method.DeclaringType is GenericInstanceType generic
                ? generic.ElementType.FullName
                : method.DeclaringType.FullName;
            return method.Name == "get_Default" && declaring == "System.Collections.Generic.EqualityComparer`1"
                || method.Name == "get_Ordinal" && declaring == "System.StringComparer";
        }
        return false;
    }

    private static bool IsEqualityComparerType(TypeReference type)
    {
        TypeReference element = type is GenericInstanceType instance ? instance.ElementType : type;
        return element.FullName == "System.Collections.Generic.IEqualityComparer`1";
    }

    private static string SetDiag(WovenSetField woven, MethodDefinition method, Instruction at, string reason) =>
        $"  {woven.DeclaringType.FullName}.{woven.Field.Name} (HashSet): {reason} in "
        + $"{method.FullName} at IL_{at.Offset:x4}";

    private static HashSet<Instruction> CollectBranchTargets(MethodDefinition method)
    {
        var targets = new HashSet<Instruction>();
        foreach (Instruction instruction in method.Body.Instructions)
        {
            switch (instruction.Operand)
            {
                case Instruction single:
                    targets.Add(single);
                    break;
                case Instruction[] many:
                    foreach (Instruction target in many)
                    {
                        targets.Add(target);
                    }

                    break;
            }
        }

        // Exception-handler entry points are reached without a branch operand.
        if (method.Body.HasExceptionHandlers)
        {
            foreach (ExceptionHandler handler in method.Body.ExceptionHandlers)
            {
                if (handler.TryStart is not null)
                {
                    targets.Add(handler.TryStart);
                }

                if (handler.TryEnd is not null)
                {
                    targets.Add(handler.TryEnd);
                }

                if (handler.HandlerStart is not null)
                {
                    targets.Add(handler.HandlerStart);
                }

                if (handler.HandlerEnd is not null)
                {
                    targets.Add(handler.HandlerEnd);
                }

                if (handler.FilterStart is not null)
                {
                    targets.Add(handler.FilterStart);
                }
            }
        }

        return targets;
    }

    private const int PopAllSentinel = int.MaxValue;

    private static (int Pops, int Pushes) StackDelta(Instruction instruction) =>
        (PopCount(instruction), PushCount(instruction));

    private static int PopCount(Instruction instruction)
    {
        switch (instruction.OpCode.StackBehaviourPop)
        {
            case StackBehaviour.Pop0:
                return 0;
            case StackBehaviour.Pop1:
            case StackBehaviour.Popi:
            case StackBehaviour.Popref:
                return 1;
            case StackBehaviour.Pop1_pop1:
            case StackBehaviour.Popi_pop1:
            case StackBehaviour.Popi_popi:
            case StackBehaviour.Popi_popi8:
            case StackBehaviour.Popi_popr4:
            case StackBehaviour.Popi_popr8:
            case StackBehaviour.Popref_pop1:
            case StackBehaviour.Popref_popi:
                return 2;
            case StackBehaviour.Popi_popi_popi:
            case StackBehaviour.Popref_popi_popi:
            case StackBehaviour.Popref_popi_popi8:
            case StackBehaviour.Popref_popi_popr4:
            case StackBehaviour.Popref_popi_popr8:
            case StackBehaviour.Popref_popi_popref:
                return 3;
            case StackBehaviour.PopAll:
                return PopAllSentinel;
            case StackBehaviour.Varpop:
                return VarPop(instruction);
            default:
                return 0;
        }
    }

    private static int PushCount(Instruction instruction)
    {
        switch (instruction.OpCode.StackBehaviourPush)
        {
            case StackBehaviour.Push0:
                return 0;
            case StackBehaviour.Push1:
            case StackBehaviour.Pushi:
            case StackBehaviour.Pushi8:
            case StackBehaviour.Pushr4:
            case StackBehaviour.Pushr8:
            case StackBehaviour.Pushref:
                return 1;
            case StackBehaviour.Push1_push1:
                return 2;
            case StackBehaviour.Varpush:
                return VarPush(instruction);
            default:
                return 0;
        }
    }

    private static int VarPop(Instruction instruction)
    {
        OpCode op = instruction.OpCode;
        if (op.Code == Code.Ret)
        {
            // A method return is treated as a control-flow break before it is ever
            // reached with the array live, so its pop count is immaterial.
            return 0;
        }

        if (instruction.Operand is IMethodSignature signature)
        {
            int count = signature.Parameters.Count;
            if (signature.HasThis && !signature.ExplicitThis && op.Code != Code.Newobj)
            {
                count++;
            }

            if (op.Code == Code.Calli)
            {
                count++; // the function pointer argument
            }

            return count;
        }

        return 0;
    }

    private static int VarPush(Instruction instruction)
    {
        OpCode op = instruction.OpCode;
        if (op.Code == Code.Newobj)
        {
            return 1;
        }

        if (instruction.Operand is IMethodSignature signature)
        {
            return signature.ReturnType is not null && signature.ReturnType.MetadataType != MetadataType.Void ? 1 : 0;
        }

        return 0;
    }

    private static bool IsLdelem(OpCode op) =>
        op.Code
            is Code.Ldelem_I
                or Code.Ldelem_I1
                or Code.Ldelem_I2
                or Code.Ldelem_I4
                or Code.Ldelem_I8
                or Code.Ldelem_U1
                or Code.Ldelem_U2
                or Code.Ldelem_U4
                or Code.Ldelem_R4
                or Code.Ldelem_R8
                or Code.Ldelem_Ref
                or Code.Ldelem_Any;

    private static bool IsStelem(OpCode op) =>
        op.Code
            is Code.Stelem_I
                or Code.Stelem_I1
                or Code.Stelem_I2
                or Code.Stelem_I4
                or Code.Stelem_I8
                or Code.Stelem_R4
                or Code.Stelem_R8
                or Code.Stelem_Ref
                or Code.Stelem_Any;

    private static bool IsFlowBreak(OpCode op) =>
        op.FlowControl is FlowControl.Branch or FlowControl.Cond_Branch or FlowControl.Return or FlowControl.Throw;

    // ------------------------------------------------------------------
    // Woven-field metadata attribute
    // ------------------------------------------------------------------
}
