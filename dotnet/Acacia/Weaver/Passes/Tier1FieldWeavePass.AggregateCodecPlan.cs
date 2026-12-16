using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static string SafeGeneratedIdentifier(string value)
    {
        var chars = value
            .Select(character => char.IsLetterOrDigit(character) || character == '_' ? character : '_')
            .ToArray();
        return new string(chars);
    }

    private static ResolvedAggregateLayout ResolveAggregateLayout(ModuleDefinition module, AggregateRoleCodec codec)
    {
        var leaves = new List<ResolvedAggregateLeaf>();
        var nodes = new Dictionary<string, AggregateNode>(System.StringComparer.Ordinal);
        var seenLeafPaths = new HashSet<string>(System.StringComparer.Ordinal);

        foreach (CanonicalAggregateLeaf manifestLeaf in codec.Layout)
        {
            if (manifestLeaf.PathSegments.Length == 0)
            {
                throw new WeaverException($"aggregate role '{codec.RoleName}' contains an empty layout path.");
            }

            string leafKey = string.Join("\u001f", manifestLeaf.PathSegments);
            if (!seenLeafPaths.Add(leafKey))
            {
                throw new WeaverException(
                    $"aggregate role '{codec.RoleName}' repeats layout path " + $"'{manifestLeaf.Path}'."
                );
            }

            TypeReference currentType = codec.ValueType;
            var segments = new List<ResolvedAggregateSegment>();
            for (int index = 0; index < manifestLeaf.PathSegments.Length; index++)
            {
                string memberName = manifestLeaf.PathSegments[index];
                (FieldDefinition Field, TypeReference OwnerType)? resolvedField = ResolveAggregateField(
                    module,
                    currentType,
                    memberName
                );
                if (resolvedField is null)
                {
                    throw new WeaverException(
                        $"aggregate role '{codec.RoleName}' layout path "
                            + $"'{manifestLeaf.Path}' names missing instance field "
                            + $"'{memberName}' on compiled type '{currentType.FullName}' or its same-assembly "
                            + "serializable base chain."
                    );
                }
                FieldDefinition field = resolvedField.Value.Field;
                TypeReference ownerType = resolvedField.Value.OwnerType;
                TypeDefinition definition = field.DeclaringType;
                if (field.IsInitOnly)
                {
                    throw new WeaverException(
                        $"aggregate role '{codec.RoleName}' layout path "
                            + $"'{manifestLeaf.Path}' reaches readonly field "
                            + $"'{field.FullName}', which cannot be reconstructed by value."
                    );
                }
                if (field.DeclaringType.Module != module)
                {
                    throw new WeaverException(
                        $"aggregate role '{codec.RoleName}' reaches field '{field.FullName}' in another "
                            + "assembly; private aggregate access helpers can only be injected into the assembly "
                            + "being woven."
                    );
                }

                TypeReference valueType = CloseAggregateFieldType(module, field.FieldType, definition, ownerType);
                AggregateAccessors accessors = EnsureAggregateAccessors(module, field);
                var segment = new ResolvedAggregateSegment(
                    module.ImportReference(ownerType),
                    field,
                    valueType,
                    accessors
                );
                segments.Add(segment);

                if (index + 1 < manifestLeaf.PathSegments.Length)
                {
                    string key = string.Join("\u001f", manifestLeaf.PathSegments.Take(index + 1));
                    string parentKey =
                        index == 0 ? string.Empty : string.Join("\u001f", manifestLeaf.PathSegments.Take(index));
                    if (!nodes.TryGetValue(key, out AggregateNode? existing))
                    {
                        TypeDefinition childDefinition = SafeResolve(valueType)
                            ?? throw new WeaverException(
                                $"aggregate role '{codec.RoleName}' cannot resolve nested type "
                                    + $"'{valueType.FullName}'."
                            );
                        if (!childDefinition.IsValueType && (childDefinition.IsAbstract || childDefinition.IsInterface))
                        {
                            throw new WeaverException(
                                $"aggregate role '{codec.RoleName}' has abstract/interface nested aggregate "
                                    + $"'{valueType.FullName}' at "
                                    + $"'{string.Join(".", manifestLeaf.PathSegments.Take(index + 1))}'."
                            );
                        }
                        if (childDefinition.IsEnum || !childDefinition.IsSerializable)
                        {
                            throw new WeaverException(
                                $"aggregate role '{codec.RoleName}' has non-[Serializable] intermediate "
                                    + $"aggregate '{valueType.FullName}' at "
                                    + $"'{string.Join(".", manifestLeaf.PathSegments.Take(index + 1))}'."
                            );
                        }
                        nodes.Add(key, new AggregateNode(key, parentKey, index + 1, valueType, segment));
                    }
                    else if (existing.ValueType.FullName != valueType.FullName)
                    {
                        throw new WeaverException(
                            $"aggregate role '{codec.RoleName}' resolves nested path "
                                + $"'{string.Join(".", manifestLeaf.PathSegments.Take(index + 1))}' to "
                                + "inconsistent types."
                        );
                    }
                }

                currentType = valueType;
            }

            (AggregateLeafKind kind, TypeReference codecType) = ClassifyAggregateLayoutLeaf(
                manifestLeaf.Tag,
                currentType,
                codec.RoleName,
                manifestLeaf.PathSegments,
                manifestLeaf.ReferenceContract
            );
            leaves.Add(new ResolvedAggregateLeaf(manifestLeaf.Tag, kind, module.ImportReference(codecType), segments));
        }

        return new ResolvedAggregateLayout(
            codec.ValueType,
            leaves,
            nodes.Values.OrderBy(node => node.Depth).ThenBy(node => node.Key).ToList()
        );
    }

    private static (AggregateLeafKind Kind, TypeReference CodecType) ClassifyAggregateLayoutLeaf(
        byte tag,
        TypeReference type,
        string roleName,
        IReadOnlyList<string> path,
        CanonicalReferenceContract? referenceContract
    )
    {
        if (tag <= ScriptFieldTagContract.MaxDynamicScalarTag)
        {
            byte? compiledTag = ScalarTagForType(type);
            if (compiledTag != tag)
            {
                throw new WeaverException(
                    $"aggregate role '{roleName}' layout leaf '{string.Join(".", path)}' carries tag "
                        + $"{tag}, but compiled type '{type.FullName}' maps to "
                        + $"{(compiledTag is null ? "no supported scalar tag" : $"tag {compiledTag.Value}")}."
                );
            }
            return (AggregateLeafKind.Scalar, type);
        }

        if (
            tag == ScriptFieldTagContract.AssetRef
            && type is GenericInstanceType assetRef
            && IsExactEngineType(assetRef.ElementType, AssetRefOpenTypeName)
            && assetRef.GenericArguments.Count == 1
        )
        {
            return (AggregateLeafKind.AssetRef, assetRef.GenericArguments[0]);
        }

        if (tag == ScriptFieldTagContract.WorldRef && InheritsFrom(type, NodeFullName))
        {
            return (AggregateLeafKind.NodeRef, type);
        }
        if (tag == ScriptFieldTagContract.WorldRef && InheritsFrom(type, ComponentFullName))
        {
            return (AggregateLeafKind.ComponentRef, type);
        }
        if (tag == ScriptFieldTagContract.ReferenceRid)
        {
            ValidateCompiledReferenceContract(
                type,
                referenceContract,
                $"aggregate role '{roleName}' layout leaf '{string.Join(".", path)}'"
            );
            return (AggregateLeafKind.SerializedReference, type);
        }

        throw new WeaverException(
            $"aggregate role '{roleName}' layout leaf '{string.Join(".", path)}' carries tag {tag}, "
                + $"which does not match compiled type '{type.FullName}'."
        );
    }

    private static void ValidateAggregateReferenceLayoutContracts(
        ModuleDefinition module,
        TypeReference rootType,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        string site
    )
    {
        foreach (
            CanonicalAggregateLeaf leaf in layout.Where(candidate =>
                candidate.Tag == ScriptFieldTagContract.ReferenceRid
            )
        )
        {
            TypeReference currentType = module.ImportReference(rootType);
            foreach (string memberName in leaf.PathSegments)
            {
                (FieldDefinition Field, TypeReference OwnerType)? resolved = ResolveAggregateField(
                    module,
                    currentType,
                    memberName
                );
                if (resolved is null)
                {
                    throw new WeaverException(
                        $"{site} RID layout path '{leaf.Path}' names missing "
                            + $"serialized field '{memberName}' on compiled type '{currentType.FullName}'."
                    );
                }
                currentType = CloseAggregateFieldType(
                    module,
                    resolved.Value.Field.FieldType,
                    resolved.Value.Field.DeclaringType,
                    resolved.Value.OwnerType
                );
            }
            ValidateCompiledReferenceContract(
                currentType,
                leaf.ReferenceContract,
                $"{site} layout leaf '{string.Join(".", leaf.Path)}'"
            );
        }
    }

    private static AggregateAccessors EnsureAggregateAccessors(ModuleDefinition module, FieldDefinition field)
    {
        string safeName = SafeGeneratedIdentifier(field.Name);
        string getterName = $"<{safeName}>k__AcaciaAggregateGet";
        string setterName = $"<{safeName}>k__AcaciaAggregateSet";
        MethodDefinition? existingGetter = field.DeclaringType.Methods.FirstOrDefault(method =>
            method.Name == getterName && !method.IsStatic && method.Parameters.Count == 0
        );
        MethodDefinition? existingSetter = field.DeclaringType.Methods.FirstOrDefault(method =>
            method.Name == setterName && !method.IsStatic && method.Parameters.Count == 1
        );
        if (existingGetter is not null && existingSetter is not null)
        {
            return new AggregateAccessors(existingGetter, existingSetter);
        }

        var getter = new MethodDefinition(
            getterName,
            MethodAttributes.Assembly | MethodAttributes.HideBySig,
            field.FieldType
        );
        FieldReference fieldReference = AggregateFieldReference(module, field);
        ILProcessor getterIl = getter.Body.GetILProcessor();
        getterIl.Emit(OpCodes.Ldarg_0);
        getterIl.Emit(OpCodes.Ldfld, fieldReference);
        getterIl.Emit(OpCodes.Ret);
        field.DeclaringType.Methods.Add(getter);

        var setter = new MethodDefinition(
            setterName,
            MethodAttributes.Assembly | MethodAttributes.HideBySig,
            module.TypeSystem.Void
        );
        setter.Parameters.Add(new ParameterDefinition("value", ParameterAttributes.None, field.FieldType));
        ILProcessor setterIl = setter.Body.GetILProcessor();
        setterIl.Emit(OpCodes.Ldarg_0);
        setterIl.Emit(OpCodes.Ldarg_1);
        setterIl.Emit(OpCodes.Stfld, fieldReference);
        setterIl.Emit(OpCodes.Ret);
        field.DeclaringType.Methods.Add(setter);
        return new AggregateAccessors(getter, setter);
    }

    private static FieldReference AggregateFieldReference(ModuleDefinition module, FieldDefinition field)
    {
        if (!field.DeclaringType.HasGenericParameters)
        {
            return field;
        }

        var owner = new GenericInstanceType(module.ImportReference(field.DeclaringType));
        foreach (GenericParameter parameter in field.DeclaringType.GenericParameters)
        {
            owner.GenericArguments.Add(parameter);
        }
        return new FieldReference(field.Name, field.FieldType, owner);
    }

    private static TypeReference CloseAggregateFieldType(
        ModuleDefinition module,
        TypeReference fieldType,
        TypeDefinition ownerDefinition,
        TypeReference closedOwner
    )
    {
        if (
            fieldType is GenericParameter parameter
            && parameter.Type == GenericParameterType.Type
            && parameter.Owner is TypeReference parameterOwner
            && (ReferenceEquals(parameterOwner, ownerDefinition) || parameterOwner.FullName == ownerDefinition.FullName)
            && closedOwner is GenericInstanceType closed
            && parameter.Position < closed.GenericArguments.Count
        )
        {
            return module.ImportReference(closed.GenericArguments[parameter.Position]);
        }

        if (fieldType is ArrayType array)
        {
            return new ArrayType(
                CloseAggregateFieldType(module, array.ElementType, ownerDefinition, closedOwner),
                array.Rank
            );
        }
        if (fieldType is GenericInstanceType generic)
        {
            var result = new GenericInstanceType(module.ImportReference(generic.ElementType));
            foreach (TypeReference argument in generic.GenericArguments)
            {
                result.GenericArguments.Add(CloseAggregateFieldType(module, argument, ownerDefinition, closedOwner));
            }
            return result;
        }
        return module.ImportReference(fieldType);
    }

    private static MethodReference CloseAggregateAccessor(
        ModuleDefinition module,
        MethodDefinition method,
        TypeReference ownerType
    )
    {
        MethodReference imported = module.ImportReference(method);
        if (ownerType is not GenericInstanceType)
        {
            return imported;
        }

        var reference = new MethodReference(imported.Name, imported.ReturnType, module.ImportReference(ownerType))
        {
            HasThis = true,
            ExplicitThis = imported.ExplicitThis,
            CallingConvention = imported.CallingConvention,
        };
        foreach (ParameterDefinition parameter in imported.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }
        return reference;
    }

    private static void EmitAggregateEncodeBody(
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
        il.Emit(OpCodes.Call, api.BeginAggregateWrite);
        il.Emit(OpCodes.Stloc, writer);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Stloc, root);

        foreach (AggregateNode node in layout.Nodes)
        {
            VariableDefinition parent = node.ParentKey.Length == 0 ? root : nodeLocals[node.ParentKey];
            EmitLoadAggregateField(module, il, parent, node.Segment);
            il.Emit(OpCodes.Stloc, nodeLocals[node.Key]);
            if (!IsValueType(node.ValueType))
            {
                EmitNormalizeAggregateClass(module, il, nodeLocals[node.Key], node.ValueType);
            }
        }

        foreach (ResolvedAggregateLeaf leaf in layout.Leaves)
        {
            il.Emit(OpCodes.Ldloc, writer);
            if (leaf.Kind == AggregateLeafKind.Scalar)
            {
                il.Emit(OpCodes.Ldc_I4, (int)leaf.Tag);
            }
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
                _ => api.AggregateWriterWrite,
            };
            il.Emit(OpCodes.Call, GenericMethodOver(write, leaf.CodecType));
        }

        il.Emit(OpCodes.Ldloc, writer);
        il.Emit(OpCodes.Callvirt, api.AggregateWriterFinish);
        il.Emit(OpCodes.Ret);
    }
}
