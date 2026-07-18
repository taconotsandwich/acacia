using System.Collections.Generic;
using System.Linq;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void EmitAggregateDecodeBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        ResolvedAggregateLayout layout)
    {
        method.Body.InitLocals = true;
        TypeReference readerType = module.ImportReference(api.AggregateFieldReaderDef);
        var reader = new VariableDefinition(readerType);
        var root = new VariableDefinition(layout.RootType);
        method.Body.Variables.Add(reader);
        method.Body.Variables.Add(root);
        var nodeLocals = new Dictionary<string, VariableDefinition>(System.StringComparer.Ordinal);
        foreach (AggregateNode node in layout.Nodes)
        {
            var local = new VariableDefinition(node.ValueType);
            method.Body.Variables.Add(local);
            nodeLocals.Add(node.Key, local);
        }

        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, api.BeginAggregateRead);
        il.Emit(OpCodes.Stloc, reader);
        EmitInitializeAggregateLocal(module, il, root, layout.RootType);
        foreach (AggregateNode node in layout.Nodes)
        {
            VariableDefinition local = nodeLocals[node.Key];
            EmitInitializeAggregateLocal(module, il, local, node.ValueType);
        }

        foreach (ResolvedAggregateLeaf leaf in layout.Leaves)
        {
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            string parentKey = leaf.Segments.Count == 1
                ? string.Empty
                : string.Join("\u001f", leaf.Segments.Take(leaf.Segments.Count - 1)
                    .Select(segment => segment.Field.Name));
            VariableDefinition parent = parentKey.Length == 0 ? root : nodeLocals[parentKey];
            EmitLoadAggregateReceiver(il, parent, terminal.OwnerType);
            il.Emit(OpCodes.Ldloc, reader);
            if (leaf.Kind == AggregateLeafKind.Scalar)
            {
                il.Emit(OpCodes.Ldc_I4, (int)leaf.Tag);
            }
            MethodReference read = leaf.Kind switch
            {
                AggregateLeafKind.AssetRef => api.AggregateReaderReadAssetRef,
                AggregateLeafKind.NodeRef => api.AggregateReaderReadNode,
                AggregateLeafKind.ComponentRef => api.AggregateReaderReadComponent,
                _ => api.AggregateReaderRead,
            };
            il.Emit(OpCodes.Call, GenericMethodOver(read, leaf.CodecType));
            il.Emit(OpCodes.Call, CloseAggregateAccessor(module, terminal.Accessors.Setter, terminal.OwnerType));
        }

        foreach (AggregateNode node in layout.Nodes.OrderByDescending(candidate => candidate.Depth))
        {
            VariableDefinition parent = node.ParentKey.Length == 0
                ? root
                : nodeLocals[node.ParentKey];
            EmitLoadAggregateReceiver(il, parent, node.Segment.OwnerType);
            il.Emit(OpCodes.Ldloc, nodeLocals[node.Key]);
            il.Emit(OpCodes.Call, CloseAggregateAccessor(
                module, node.Segment.Accessors.Setter, node.Segment.OwnerType));
        }

        il.Emit(OpCodes.Ldloc, reader);
        il.Emit(OpCodes.Callvirt, api.AggregateReaderFinish);
        il.Emit(OpCodes.Ldloc, root);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitLoadAggregateField(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition owner,
        ResolvedAggregateSegment segment)
    {
        EmitLoadAggregateReceiver(il, owner, segment.OwnerType);
        il.Emit(OpCodes.Call, CloseAggregateAccessor(
            module, segment.Accessors.Getter, segment.OwnerType));
    }

    private static void EmitLoadAggregateReceiver(
        ILProcessor il,
        VariableDefinition owner,
        TypeReference ownerType)
    {
        il.Emit(IsValueType(ownerType) ? OpCodes.Ldloca : OpCodes.Ldloc, owner);
    }

    private static void EmitNormalizeAggregateClass(
        ModuleDefinition module,
        ILProcessor il,
        VariableDefinition local,
        TypeReference type)
    {
        var ready = Instruction.Create(OpCodes.Nop);
        il.Emit(OpCodes.Ldloc, local);
        il.Emit(OpCodes.Brtrue, ready);
        EmitCreateAggregateClass(module, il, type);
        il.Emit(OpCodes.Stloc, local);
        il.Append(ready);
    }

    private static void EmitCreateAggregateClass(
        ModuleDefinition module,
        ILProcessor il,
        TypeReference type)
    {
        TypeDefinition definition = SafeResolve(type)
            ?? throw new WeaverException(
                $"cannot resolve aggregate class '{type.FullName}' for default construction.");
        MethodDefinition factory = EnsureAggregateFactory(module, definition);
        il.Emit(OpCodes.Call, CloseAggregateFactory(module, factory, type));
    }

    private static MethodDefinition EnsureAggregateFactory(
        ModuleDefinition module,
        TypeDefinition type)
    {
        const string factoryName = "<Acacia>k__AggregateCreate";
        MethodDefinition? existing = type.Methods.FirstOrDefault(method =>
            method.Name == factoryName && method.IsStatic && method.Parameters.Count == 0);
        if (existing is not null)
        {
            return existing;
        }

        MethodDefinition constructor = type.Methods.FirstOrDefault(method =>
            method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0)
            ?? throw new WeaverException(
                $"serializable aggregate class '{type.FullName}' must declare a parameterless " +
                "constructor so null/default values can run its field initializers.");
        var factory = new MethodDefinition(
            factoryName,
            MethodAttributes.Assembly | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.ImportReference(type));
        ILProcessor il = factory.Body.GetILProcessor();
        il.Emit(OpCodes.Newobj, constructor);
        il.Emit(OpCodes.Ret);
        type.Methods.Add(factory);
        return factory;
    }

    private static MethodReference CloseAggregateFactory(
        ModuleDefinition module,
        MethodDefinition factory,
        TypeReference closedType)
    {
        MethodReference imported = module.ImportReference(factory);
        if (closedType is not GenericInstanceType)
        {
            return imported;
        }
        return new MethodReference(
            imported.Name,
            imported.ReturnType,
            module.ImportReference(closedType))
        {
            HasThis = false,
            CallingConvention = imported.CallingConvention,
        };
    }

    private static GenericInstanceType AggregateFuncType(
        ModuleDefinition module,
        TypeReference argument,
        TypeReference result)
    {
        var funcOpen = new TypeReference(
            "System", "Func`2", module, module.TypeSystem.CoreLibrary);
        var first = new GenericParameter(funcOpen);
        var second = new GenericParameter(funcOpen);
        funcOpen.GenericParameters.Add(first);
        funcOpen.GenericParameters.Add(second);
        var closed = new GenericInstanceType(funcOpen);
        closed.GenericArguments.Add(argument);
        closed.GenericArguments.Add(result);
        return closed;
    }

    private static void EmitAggregateCodecDelegate(
        ModuleDefinition module,
        ILProcessor il,
        MethodDefinition method,
        TypeReference argument,
        TypeReference result)
    {
        GenericInstanceType funcType = AggregateFuncType(module, argument, result);
        var ctor = new MethodReference(".ctor", module.TypeSystem.Void, funcType)
        {
            HasThis = true,
        };
        ctor.Parameters.Add(new ParameterDefinition(module.TypeSystem.Object));
        ctor.Parameters.Add(new ParameterDefinition(module.TypeSystem.IntPtr));
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ldftn, method);
        il.Emit(OpCodes.Newobj, ctor);
    }

    private static void EmitReferenceAggregateCodecDelegates(
        ModuleDefinition module,
        ILProcessor il,
        AggregateRoleCodec codec,
        TypeReference valueType)
    {
        if (!codec.ContainsSerializedReferences)
        {
            throw new WeaverException(
                $"aggregate role '{codec.RoleName}' does not contain serialized references.");
        }
        EmitEngineGenericDelegate(
            module,
            il,
            "Acacia.Engine.AcaciaReferenceValueEncoder`1",
            valueType,
            codec.Encode);
        EmitEngineGenericDelegate(
            module,
            il,
            "Acacia.Engine.AcaciaReferenceAggregateDecoder`1",
            valueType,
            codec.Decode);
    }

    private static void EmitEngineGenericDelegate(
        ModuleDefinition module,
        ILProcessor il,
        string delegateFullName,
        TypeReference valueType,
        MethodDefinition method)
    {
        TypeDefinition delegateDefinition = WeaveApi.ResolveEngineType(
            module,
            delegateFullName,
            out bool delegateLocal);
        TypeReference delegateOpen = delegateLocal
            ? delegateDefinition
            : module.ImportReference(delegateDefinition);
        var delegateType = new GenericInstanceType(delegateOpen);
        delegateType.GenericArguments.Add(valueType);
        var constructor = new MethodReference(
            ".ctor",
            module.TypeSystem.Void,
            delegateType)
        {
            HasThis = true,
        };
        constructor.Parameters.Add(new ParameterDefinition(module.TypeSystem.Object));
        constructor.Parameters.Add(new ParameterDefinition(module.TypeSystem.IntPtr));
        il.Emit(OpCodes.Ldnull);
        il.Emit(OpCodes.Ldftn, method);
        il.Emit(OpCodes.Newobj, constructor);
    }

    private static void EmitOptionalAggregateCodecDelegates(
        ModuleDefinition module,
        ILProcessor il,
        AggregateRoleCodec? codec,
        TypeReference valueType)
    {
        if (codec is null)
        {
            il.Emit(OpCodes.Ldnull);
            il.Emit(OpCodes.Ldnull);
            return;
        }

        if (codec.ContainsSerializedReferences)
        {
            throw new WeaverException(
                $"RID-bearing aggregate role '{codec.RoleName}' requires graph-aware codec delegates.");
        }

        EmitAggregateCodecDelegate(
            module,
            il,
            codec.Encode,
            valueType,
            new ArrayType(module.TypeSystem.Byte));
        EmitAggregateCodecDelegate(
            module,
            il,
            codec.Decode,
            new ArrayType(module.TypeSystem.Byte),
            valueType);
    }
}
