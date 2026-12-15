using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void RewriteAggregateFieldAccess(
        ModuleDefinition module,
        WeaveApi api,
        IReadOnlyList<MethodDefinition> methods,
        IReadOnlyDictionary<FieldDefinition, WovenAggregateField> plan,
        IReadOnlyList<AggregateMutationRewrite> rewrites
    )
    {
        var byMethod = rewrites
            .GroupBy(rewrite => rewrite.Method)
            .ToDictionary(group => group.Key, group => group.ToList());
        foreach (MethodDefinition method in methods)
        {
            if (byMethod.TryGetValue(method, out List<AggregateMutationRewrite>? methodRewrites))
            {
                foreach (
                    AggregateMutationRewrite rewrite in methodRewrites.OrderByDescending(candidate =>
                        candidate.Root.Offset
                    )
                )
                {
                    ApplyAggregateMutationRewrite(module, api, rewrite);
                }
            }

            bool isConstructor = method.IsConstructor && !method.IsStatic;
            ILProcessor il = method.Body.GetILProcessor();
            foreach (Instruction instruction in method.Body.Instructions.ToArray())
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
                    && isConstructor
                    && method.DeclaringType == woven.Field.DeclaringType
                )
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
                else if (instruction.OpCode == OpCodes.Ldflda)
                {
                    throw new WeaverException(
                        $"unplanned aggregate managed address remains at '{method.FullName}' "
                            + $"IL_{instruction.Offset:x4} for '{woven.Field.FullName}'."
                    );
                }
            }
        }
    }

    private static void ApplyAggregateMutationRewrite(
        ModuleDefinition module,
        WeaveApi api,
        AggregateMutationRewrite rewrite
    )
    {
        MethodDefinition method = rewrite.Method;
        ILProcessor il = method.Body.GetILProcessor();
        var reference = (FieldReference)rewrite.Root.Operand;
        var owner = new VariableDefinition(method.Module.ImportReference(reference.DeclaringType));
        var scratch = new VariableDefinition(method.Module.ImportReference(rewrite.Woven.Field.FieldType));
        method.Body.Variables.Add(owner);
        method.Body.Variables.Add(scratch);
        method.Body.InitLocals = true;

        rewrite.Root.OpCode = OpCodes.Stloc;
        rewrite.Root.Operand = owner;
        InsertAfterInOrder(
            il,
            rewrite.Root,
            il.Create(OpCodes.Ldloc, owner),
            il.Create(OpCodes.Call, rewrite.Woven.Getter),
            il.Create(OpCodes.Stloc, scratch),
            il.Create(rewrite.AddressRoot ? OpCodes.Ldloca : OpCodes.Ldloc, scratch)
        );

        if (rewrite.Analysis.WritePaths.Count == 0)
        {
            return;
        }

        if (rewrite.Woven.PreserveConstructorScratch || rewrite.Analysis.WritePaths.Any(path => path.Length == 0))
        {
            InsertAfterInOrder(
                il,
                rewrite.Analysis.Sink!,
                il.Create(OpCodes.Ldloc, owner),
                il.Create(OpCodes.Ldloc, scratch),
                il.Create(OpCodes.Call, rewrite.Woven.Setter)
            );
            return;
        }

        AggregateRootLeaf[] affectedLeaves = rewrite
            .Woven.Leaves.Where(leaf => rewrite.Analysis.WritePaths.Any(path => AggregatePathCoversLeaf(path, leaf)))
            .ToArray();
        if (affectedLeaves.Length == 0)
        {
            throw new WeaverException(
                $"aggregate mutation in '{method.FullName}' produced no flattened leaf writeback for "
                    + $"'{rewrite.Woven.Field.FullName}'."
            );
        }

        MethodDefinition atomicWriteback = GetOrCreateAggregateAtomicWriteback(
            module,
            api,
            rewrite.Woven,
            affectedLeaves
        );
        InsertAfterInOrder(
            il,
            rewrite.Analysis.Sink!,
            il.Create(OpCodes.Ldloc, owner),
            il.Create(OpCodes.Ldloc, scratch),
            il.Create(OpCodes.Call, atomicWriteback)
        );
    }

    private static MethodDefinition GetOrCreateAggregateAtomicWriteback(
        ModuleDefinition module,
        WeaveApi api,
        WovenAggregateField woven,
        IReadOnlyList<AggregateRootLeaf> affectedLeaves
    )
    {
        string key = string.Join(
            "\u001f",
            affectedLeaves.Select(leaf => leaf.StorageName).OrderBy(name => name, System.StringComparer.Ordinal)
        );
        if (woven.AtomicWritebacks.TryGetValue(key, out MethodDefinition? existing))
        {
            return existing;
        }

        string safeName = SafeGeneratedIdentifier(woven.Field.Name);
        var helper = new MethodDefinition(
            $"<{safeName}>k__AggregateAtomicWriteback{woven.AtomicWritebacks.Count}",
            MethodAttributes.Assembly | MethodAttributes.HideBySig,
            module.TypeSystem.Void
        );
        helper.Parameters.Add(
            new ParameterDefinition("value", ParameterAttributes.None, module.ImportReference(woven.Field.FieldType))
        );
        EmitAggregateRootWriteBody(module, api, helper, woven, affectedLeaves);
        woven.DeclaringType.Methods.Add(helper);
        woven.AtomicWritebacks.Add(key, helper);
        return helper;
    }

    private static bool AggregatePathCoversLeaf(IReadOnlyList<FieldReference> path, AggregateRootLeaf leaf)
    {
        if (path.Count > leaf.Segments.Count)
        {
            return false;
        }
        for (int index = 0; index < path.Count; index++)
        {
            FieldDefinition? written = path[index].Resolve();
            if (written != leaf.Segments[index].Field)
            {
                return false;
            }
        }
        return true;
    }

    private enum AggregateLeafKind
    {
        Scalar,
        AssetRef,
        NodeRef,
        ComponentRef,
        SerializedReference,
    }

    private sealed record AggregateAccessors(MethodDefinition Getter, MethodDefinition Setter);

    private sealed record ResolvedAggregateSegment(
        TypeReference OwnerType,
        FieldDefinition Field,
        TypeReference ValueType,
        AggregateAccessors Accessors
    );

    private sealed record ResolvedAggregateLeaf(
        byte Tag,
        AggregateLeafKind Kind,
        TypeReference CodecType,
        IReadOnlyList<ResolvedAggregateSegment> Segments
    );

    private sealed record AggregateNode(
        string Key,
        string ParentKey,
        int Depth,
        TypeReference ValueType,
        ResolvedAggregateSegment Segment
    );

    private sealed class ResolvedAggregateLayout
    {
        public ResolvedAggregateLayout(
            TypeReference rootType,
            IReadOnlyList<ResolvedAggregateLeaf> leaves,
            IReadOnlyList<AggregateNode> nodes
        )
        {
            RootType = rootType;
            Leaves = leaves;
            Nodes = nodes;
        }

        public TypeReference RootType { get; }
        public IReadOnlyList<ResolvedAggregateLeaf> Leaves { get; }
        public IReadOnlyList<AggregateNode> Nodes { get; }
    }

    private static void CreateAggregateRoleCodecMethods(
        ModuleDefinition module,
        WeaveApi api,
        TypeDefinition owner,
        AggregateRoleCodec codec
    )
    {
        if (codec.Encode is not null && codec.Decode is not null)
        {
            return;
        }

        ResolvedAggregateLayout layout = ResolveAggregateLayout(module, codec);
        string safeRoleName = SafeGeneratedIdentifier(codec.RoleName);

        if (codec.ContainsSerializedReferences)
        {
            TypeDefinition writerDefinition = WeaveApi.ResolveEngineType(
                module,
                ManagedTypeNames.AcaciaReferenceValueWriter,
                out bool writerLocal
            );
            TypeReference writerType = writerLocal ? writerDefinition : module.ImportReference(writerDefinition);
            TypeDefinition resolverDefinition = WeaveApi.ResolveEngineType(
                module,
                ManagedTypeNames.AcaciaReferenceValueResolver,
                out bool resolverLocal
            );
            TypeReference resolverType = resolverLocal
                ? resolverDefinition
                : module.ImportReference(resolverDefinition);

            var referenceEncode = new MethodDefinition(
                $"<{safeRoleName}>k__AggregateReferenceEncode",
                MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
                module.TypeSystem.Void
            );
            referenceEncode.Parameters.Add(new ParameterDefinition("writer", ParameterAttributes.None, writerType));
            referenceEncode.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, codec.ValueType));
            EmitAggregateReferenceEncodeBody(module, api, referenceEncode, layout);
            owner.Methods.Add(referenceEncode);
            codec.Encode = referenceEncode;

            var referenceDecode = new MethodDefinition(
                $"<{safeRoleName}>k__AggregateReferenceDecode",
                MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
                codec.ValueType
            );
            referenceDecode.Parameters.Add(
                new ParameterDefinition("payload", ParameterAttributes.None, new ArrayType(module.TypeSystem.Byte))
            );
            referenceDecode.Parameters.Add(new ParameterDefinition("resolver", ParameterAttributes.None, resolverType));
            EmitAggregateReferenceDecodeBody(module, api, referenceDecode, layout);
            owner.Methods.Add(referenceDecode);
            codec.Decode = referenceDecode;
            return;
        }

        var encode = new MethodDefinition(
            $"<{safeRoleName}>k__AggregateEncode",
            MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
            new ArrayType(module.TypeSystem.Byte)
        );
        encode.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, codec.ValueType));
        EmitAggregateEncodeBody(module, api, encode, layout);
        owner.Methods.Add(encode);
        codec.Encode = encode;

        var decode = new MethodDefinition(
            $"<{safeRoleName}>k__AggregateDecode",
            MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
            codec.ValueType
        );
        decode.Parameters.Add(
            new ParameterDefinition("payload", ParameterAttributes.None, new ArrayType(module.TypeSystem.Byte))
        );
        EmitAggregateDecodeBody(module, api, decode, layout);
        owner.Methods.Add(decode);
        codec.Decode = decode;
    }

    private static void EmitAggregateReferenceEncodeBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        ResolvedAggregateLayout layout
    )
    {
        method.Body.InitLocals = true;
        TypeReference writerType = module.ImportReference(api.AggregateFieldWriterDef);
        var writer = new VariableDefinition(writerType);
        var root = new VariableDefinition(layout.RootType);
        method.Body.Variables.Add(writer);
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
        il.Emit(OpCodes.Call, api.BeginAggregateReferenceWrite);
        il.Emit(OpCodes.Stloc, writer);
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Stloc, root);

        foreach (AggregateNode node in layout.Nodes)
        {
            VariableDefinition parent = node.ParentKey.Length == 0 ? root : nodeLocals[node.ParentKey];
            EmitLoadAggregateField(module, il, parent, node.Segment);
            il.Emit(OpCodes.Stloc, nodeLocals[node.Key]);
            if (!IsValueType(node.ValueType))
                EmitNormalizeAggregateClass(module, il, nodeLocals[node.Key], node.ValueType);
        }

        foreach (ResolvedAggregateLeaf leaf in layout.Leaves)
        {
            il.Emit(OpCodes.Ldloc, writer);
            if (leaf.Kind == AggregateLeafKind.Scalar)
                il.Emit(OpCodes.Ldc_I4, (int)leaf.Tag);
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            string parentKey =
                leaf.Segments.Count == 1
                    ? string.Empty
                    : string.Join(
                        "\u001f",
                        leaf.Segments.Take(leaf.Segments.Count - 1).Select(segment => segment.Field.Name)
                    );
            VariableDefinition parent = parentKey.Length == 0 ? root : nodeLocals[parentKey];
            EmitLoadAggregateField(module, il, parent, terminal);

            MethodReference write = leaf.Kind switch
            {
                AggregateLeafKind.AssetRef => api.AggregateWriterWriteAssetRef,
                AggregateLeafKind.NodeRef => api.AggregateWriterWriteNode,
                AggregateLeafKind.ComponentRef => api.AggregateWriterWriteComponent,
                AggregateLeafKind.SerializedReference => api.AggregateWriterWriteSerializedReference,
                _ => api.AggregateWriterWrite,
            };
            il.Emit(OpCodes.Call, GenericMethodOver(write, leaf.CodecType));
        }

        il.Emit(OpCodes.Ldloc, writer);
        il.Emit(OpCodes.Callvirt, api.AggregateWriterFinishReference);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitAggregateReferenceDecodeBody(
        ModuleDefinition module,
        WeaveApi api,
        MethodDefinition method,
        ResolvedAggregateLayout layout
    )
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
        il.Emit(OpCodes.Ldarg_1);
        il.Emit(OpCodes.Call, api.BeginAggregateReferenceRead);
        il.Emit(OpCodes.Stloc, reader);
        EmitInitializeAggregateLocal(module, il, root, layout.RootType);
        foreach (AggregateNode node in layout.Nodes)
            EmitInitializeAggregateLocal(module, il, nodeLocals[node.Key], node.ValueType);

        foreach (ResolvedAggregateLeaf leaf in layout.Leaves)
        {
            ResolvedAggregateSegment terminal = leaf.Segments[^1];
            string parentKey =
                leaf.Segments.Count == 1
                    ? string.Empty
                    : string.Join(
                        "\u001f",
                        leaf.Segments.Take(leaf.Segments.Count - 1).Select(segment => segment.Field.Name)
                    );
            VariableDefinition parent = parentKey.Length == 0 ? root : nodeLocals[parentKey];
            EmitLoadAggregateReceiver(il, parent, terminal.OwnerType);
            il.Emit(OpCodes.Ldloc, reader);
            if (leaf.Kind == AggregateLeafKind.Scalar)
                il.Emit(OpCodes.Ldc_I4, (int)leaf.Tag);
            if (leaf.Kind == AggregateLeafKind.SerializedReference)
            {
                il.Emit(OpCodes.Ldstr, string.Join(".", leaf.Segments.Select(segment => segment.Field.Name)));
            }
            MethodReference read = leaf.Kind switch
            {
                AggregateLeafKind.AssetRef => api.AggregateReaderReadAssetRef,
                AggregateLeafKind.NodeRef => api.AggregateReaderReadNode,
                AggregateLeafKind.ComponentRef => api.AggregateReaderReadComponent,
                AggregateLeafKind.SerializedReference => api.AggregateReaderReadSerializedReference,
                _ => api.AggregateReaderRead,
            };
            il.Emit(OpCodes.Call, GenericMethodOver(read, leaf.CodecType));
            il.Emit(OpCodes.Call, CloseAggregateAccessor(module, terminal.Accessors.Setter, terminal.OwnerType));
        }

        foreach (AggregateNode node in layout.Nodes.OrderByDescending(candidate => candidate.Depth))
        {
            VariableDefinition parent = node.ParentKey.Length == 0 ? root : nodeLocals[node.ParentKey];
            EmitLoadAggregateReceiver(il, parent, node.Segment.OwnerType);
            il.Emit(OpCodes.Ldloc, nodeLocals[node.Key]);
            il.Emit(
                OpCodes.Call,
                CloseAggregateAccessor(module, node.Segment.Accessors.Setter, node.Segment.OwnerType)
            );
        }

        il.Emit(OpCodes.Ldloc, reader);
        il.Emit(OpCodes.Callvirt, api.AggregateReaderFinish);
        il.Emit(OpCodes.Ldloc, root);
        il.Emit(OpCodes.Ret);
    }
}
