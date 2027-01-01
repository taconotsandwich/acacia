using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void ValidateResolvedLayoutOwners(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> scriptTypes,
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes
    )
    {
        var scriptDefinitions = new HashSet<TypeDefinition>();
        var scriptSignatures = new Dictionary<ulong, byte[]>();
        foreach (CanonicalTypeMetadata type in scriptTypes)
        {
            TypeDefinition definition = ResolveLocalManifestTypeDefinition(module, type);
            RecordLayoutSignature(scriptSignatures, type, "script packet");
            if (!scriptDefinitions.Add(definition) && TotalGenericArity(definition) == 0)
            {
                throw new WeaverException(
                    $"managed type '{definition.FullName}' has more than one script packet layout identity."
                );
            }
        }

        var referenceDefinitions = new HashSet<TypeDefinition>();
        var referenceSignatures = new Dictionary<ulong, byte[]>();
        foreach (CanonicalTypeMetadata type in referenceTypes)
        {
            TypeDefinition definition = ResolveLocalManifestTypeDefinition(module, type);
            RecordLayoutSignature(referenceSignatures, type, "reference");
            if (scriptDefinitions.Contains(definition))
            {
                throw new WeaverException(
                    $"managed type '{definition.FullName}' has colliding script/reference layout identities."
                );
            }
            if (!referenceDefinitions.Add(definition) && TotalGenericArity(definition) == 0)
            {
                throw new WeaverException(
                    $"managed type '{definition.FullName}' has more than one reference layout identity."
                );
            }
        }
    }

    private static void RecordLayoutSignature(
        Dictionary<ulong, byte[]> signatures,
        CanonicalTypeMetadata type,
        string kind
    )
    {
        if (signatures.TryGetValue(type.LayoutFingerprint, out byte[]? existing))
        {
            if (!existing.AsSpan().SequenceEqual(type.LayoutSignature))
            {
                throw new WeaverException(
                    $"distinct {kind} layouts collide at 0x{type.LayoutFingerprint:X16} ({type.FullName})."
                );
            }
            return;
        }
        signatures.Add(type.LayoutFingerprint, type.LayoutSignature);
    }

    private static void EmbedOwnerLayoutMetadata(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> scriptTypes,
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes
    )
    {
        TypeDefinition scriptBase = WeaveApi.ResolveEngineType(module, AcaciaScriptFullName, out _);
        MethodDefinition scriptLayoutGetter = scriptBase.Methods.FirstOrDefault(method =>
            method.Name == "get_WovenScriptLayoutId" && method.Parameters.Count == 0
        ) ?? throw new WeaverException($"'{AcaciaScriptFullName}' has no WovenScriptLayoutId getter.");
        foreach (
            IGrouping<TypeDefinition, CanonicalTypeMetadata> group in scriptTypes.GroupBy(type =>
                ResolveLocalManifestTypeDefinition(module, type)
            )
        )
        {
            TypeDefinition definition = group.Key;
            (TypeReference ClosedType, ulong LayoutId)[] variants = group
                .OrderBy(type => type.FullName, StringComparer.Ordinal)
                .Select(type => (ResolveManifestType(module, type.FullName).ClosedType, type.LayoutFingerprint))
                .ToArray();
            ValidateClosedVariantIdentities(definition, variants.Select(variant => variant.ClosedType));
            if (variants.Length == 1 && TotalGenericArity(definition) == 0)
            {
                AddConstantOverride(module, definition, scriptLayoutGetter, variants[0].LayoutId);
            }
            else
            {
                AddDispatchedConstantOverride(module, definition, scriptLayoutGetter, variants);
            }
        }

        if (referenceTypes.Count == 0)
            return;
        MethodReference typeIdentity = ReferenceIdentityConstructor(module, ManagedTypeNames.ReferenceTypeId);
        MethodReference layoutIdentity = ReferenceIdentityConstructor(module, ManagedTypeNames.ReferenceLayoutId);
        foreach (
            IGrouping<TypeDefinition, CanonicalTypeMetadata> group in referenceTypes.GroupBy(type =>
                ResolveLocalManifestTypeDefinition(module, type)
            )
        )
        {
            TypeDefinition definition = group.Key;
            (CanonicalTypeMetadata Manifest, TypeReference ClosedType)[] variants = group
                .OrderBy(type => type.FullName, StringComparer.Ordinal)
                .Select(type => (type, ResolveWovenManifestType(module, type).ClosedType))
                .ToArray();
            ValidateClosedVariantIdentities(definition, variants.Select(variant => variant.ClosedType));
            bool needsDispatch = variants.Length != 1 || TotalGenericArity(definition) != 0;
            if (!needsDispatch)
            {
                AddConstantProperty(
                    module,
                    definition,
                    "AcaciaReferenceTypeId",
                    variants[0].Manifest.TypeId,
                    typeIdentity
                );
                AddConstantProperty(
                    module,
                    definition,
                    "AcaciaReferenceLayoutId",
                    variants[0].Manifest.LayoutFingerprint,
                    layoutIdentity
                );
                continue;
            }
            AddDispatchedConstantProperty(
                module,
                definition,
                "AcaciaReferenceTypeId",
                variants.Select(variant => (variant.ClosedType, variant.Manifest.TypeId)).ToArray(),
                typeIdentity
            );
            AddDispatchedConstantProperty(
                module,
                definition,
                "AcaciaReferenceLayoutId",
                variants.Select(variant => (variant.ClosedType, variant.Manifest.LayoutFingerprint)).ToArray(),
                layoutIdentity
            );
        }
    }

    private static void ValidateClosedVariantIdentities(TypeDefinition definition, IEnumerable<TypeReference> variants)
    {
        TypeReference[] values = variants.ToArray();
        if (values.Select(type => type.FullName).Distinct(StringComparer.Ordinal).Count() != values.Length)
        {
            throw new WeaverException(
                $"managed generic type '{definition.FullName}' repeats a closed manifest identity."
            );
        }
    }

    private static void PatchGeneratedLayoutPlaceholders(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> scriptTypes,
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes
    )
    {
        Dictionary<ulong, ulong> expected = scriptTypes
            .Concat(referenceTypes)
            .ToDictionary(type => type.TypeId, type => type.LayoutFingerprint);
        if (expected.Count == 0)
            return;
        TypeDefinition[] owners = new[]
        {
            module.GetType(ManagedTypeNames.ScriptRegistration),
            module.GetType(ManagedTypeNames.GeneratedReferenceFactoryRegistration),
        }
            .OfType<TypeDefinition>()
            .ToArray();
        if (owners.Length == 0)
        {
            throw new WeaverException(
                $"assembly '{module.Assembly.Name.Name}' omits Weaver-owned generated layout placeholders."
            );
        }
        var getters = new Dictionary<ulong, MethodDefinition>();
        foreach (
            PropertyDefinition property in owners
                .SelectMany(owner => owner.Properties)
                .Where(property => property.Name.StartsWith("Type_", StringComparison.Ordinal))
        )
        {
            const string prefix = "Type_";
            if (
                !property.Name.StartsWith(prefix, StringComparison.Ordinal)
                || property.Name.Length != prefix.Length + 16
                || !ulong.TryParse(
                    property.Name[prefix.Length..],
                    System.Globalization.NumberStyles.AllowHexSpecifier,
                    System.Globalization.CultureInfo.InvariantCulture,
                    out ulong typeId
                )
                || property.GetMethod is null
                || property.SetMethod is not null
                || property.PropertyType.MetadataType != MetadataType.UInt64
            )
            {
                throw new WeaverException(
                    $"generated registration contains malformed layout placeholder " + $"property '{property.Name}'."
                );
            }
            if (!expected.ContainsKey(typeId))
            {
                throw new WeaverException(
                    $"generated registration placeholder '{property.Name}' has no exact manifest owner."
                );
            }
            if (!getters.TryAdd(typeId, property.GetMethod))
            {
                throw new WeaverException($"generated registration repeats type ID 0x{typeId:X16}.");
            }
        }
        ulong[] missing = expected.Keys.Except(getters.Keys).Order().ToArray();
        if (missing.Length != 0)
        {
            throw new WeaverException(
                $"generated registration omits layout placeholders for: "
                    + string.Join(", ", missing.Select(typeId => $"0x{typeId:X16}"))
                    + "."
            );
        }

        ValidateGeneratedRegistrationCalls(module, getters);
        foreach ((ulong typeId, MethodDefinition getter) in getters)
        {
            if (!IsZeroLayoutPlaceholder(getter))
            {
                throw new WeaverException(
                    $"generated registration placeholder 'Type_{typeId:X16}' is not untouched zero."
                );
            }
            getter.Body.Instructions.Clear();
            getter.Body.ExceptionHandlers.Clear();
            getter.Body.Variables.Clear();
            ILProcessor il = getter.Body.GetILProcessor();
            il.Emit(OpCodes.Ldc_I8, unchecked((long)expected[typeId]));
            il.Emit(OpCodes.Ret);
        }
    }

    private static bool IsZeroLayoutPlaceholder(MethodDefinition getter)
    {
        if (
            !getter.IsStatic
            || getter.Parameters.Count != 0
            || !getter.HasBody
            || getter.Body.ExceptionHandlers.Count != 0
            || getter.Body.Variables.Count != 0
        )
        {
            return false;
        }
        Instruction[] instructions = getter
            .Body.Instructions.Where(instruction => instruction.OpCode != OpCodes.Nop)
            .ToArray();
        if (instructions.Length == 2)
        {
            return instructions[0].OpCode == OpCodes.Ldc_I8
                && instructions[0].Operand is long value
                && value == 0
                && instructions[1].OpCode == OpCodes.Ret;
        }
        return instructions.Length == 3
            && instructions[0].OpCode == OpCodes.Ldc_I4_0
            && instructions[1].OpCode.Code is Code.Conv_I8 or Code.Conv_U8
            && instructions[2].OpCode == OpCodes.Ret;
    }

    private static void ValidateGeneratedRegistrationCalls(
        ModuleDefinition module,
        IReadOnlyDictionary<ulong, MethodDefinition> getters
    )
    {
        Dictionary<MethodDefinition, ulong> typeIds = getters.ToDictionary(pair => pair.Value, pair => pair.Key);
        var usage = getters.Keys.ToDictionary(typeId => typeId, _ => 0);
        bool hasGeneratedRegistration = false;
        foreach (MethodDefinition method in module.GetTypes().SelectMany(type => type.Methods))
        {
            if (
                !method.HasBody
                || method.DeclaringType.FullName
                    is not ManagedTypeNames.ScriptRegistration
                        and not ManagedTypeNames.GeneratedReferenceFactoryRegistration
            )
                continue;
            if (method.Name is "RegisterAll" or "RegisterManagedFactories")
                hasGeneratedRegistration = true;
            Mono.Collections.Generic.Collection<Instruction> instructions = method.Body.Instructions;
            for (int index = 0; index < instructions.Count; index++)
            {
                if (!IsLayoutRegistrationCall(instructions[index]))
                    continue;
                int getterIndex = FindLayoutGetter(instructions, index, typeIds, out ulong typeId);
                if (
                    getterIndex < 1
                    || instructions[getterIndex - 1].OpCode != OpCodes.Ldc_I8
                    || instructions[getterIndex - 1].Operand is not long rawTypeId
                    || unchecked((ulong)rawTypeId) != typeId
                )
                {
                    throw new WeaverException(
                        $"generated registration '{method.FullName}' does not pair its type ID with "
                            + "the exact Weaver-owned layout placeholder."
                    );
                }
                usage[typeId]++;
            }
        }
        ulong[] unused = hasGeneratedRegistration
            ? usage.Where(pair => pair.Value == 0).Select(pair => pair.Key).Order().ToArray()
            : [];
        if (unused.Length != 0)
        {
            throw new WeaverException(
                "generated layout placeholders are not consumed by registration calls: "
                    + string.Join(", ", unused.Select(typeId => $"0x{typeId:X16}"))
                    + "."
            );
        }
    }

    private static bool IsLayoutRegistrationCall(Instruction instruction)
    {
        if (
            instruction.OpCode.Code is not Code.Call and not Code.Callvirt
            || instruction.Operand is not MethodReference method
        )
        {
            return false;
        }
        return method.DeclaringType.FullName switch
        {
            ManagedTypeNames.ScriptRuntime => method.Name is "RegisterScript" or "RegisterManagedScriptFactory",
            ManagedTypeNames.ScriptReferenceRuntime => method.Name == "RegisterFactory",
            _ => false,
        };
    }

    private static int FindLayoutGetter(
        Mono.Collections.Generic.Collection<Instruction> instructions,
        int registrationIndex,
        IReadOnlyDictionary<MethodDefinition, ulong> typeIds,
        out ulong typeId
    )
    {
        int lowerBound = Math.Max(0, registrationIndex - 32);
        for (int index = registrationIndex - 1; index >= lowerBound; index--)
        {
            if (
                instructions[index].OpCode.Code is not Code.Call and not Code.Callvirt
                || instructions[index].Operand is not MethodReference method
            )
            {
                continue;
            }
            MethodDefinition? definition;
            try
            {
                definition = method.Resolve();
            }
            catch (AssemblyResolutionException)
            {
                definition = null;
            }
            if (definition is not null && typeIds.TryGetValue(definition, out typeId))
                return index;
            break;
        }
        typeId = 0;
        return -1;
    }

    private static void AddConstantOverride(
        ModuleDefinition module,
        TypeDefinition type,
        MethodDefinition baseGetter,
        ulong value
    )
    {
        if (type.Methods.Any(method => method.Name == baseGetter.Name && method.Parameters.Count == 0))
            throw new WeaverException($"type '{type.FullName}' collides with Weaver-owned layout metadata.");
        var getter = new MethodDefinition(
            baseGetter.Name,
            MethodAttributes.Family
                | MethodAttributes.Virtual
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName,
            module.TypeSystem.UInt64
        );
        getter.Overrides.Add(module.ImportReference(baseGetter));
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldc_I8, unchecked((long)value));
        il.Emit(OpCodes.Ret);
        type.Methods.Add(getter);
    }

    private static void AddDispatchedConstantOverride(
        ModuleDefinition module,
        TypeDefinition type,
        MethodDefinition baseGetter,
        IReadOnlyList<(TypeReference ClosedType, ulong LayoutId)> variants
    )
    {
        if (type.Methods.Any(method => method.Name == baseGetter.Name && method.Parameters.Count == 0))
        {
            throw new WeaverException($"type '{type.FullName}' collides with Weaver-owned layout metadata.");
        }
        var getter = new MethodDefinition(
            baseGetter.Name,
            MethodAttributes.Family
                | MethodAttributes.Virtual
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName,
            module.TypeSystem.UInt64
        );
        getter.Overrides.Add(module.ImportReference(baseGetter));
        ILProcessor il = getter.Body.GetILProcessor();
        foreach ((TypeReference closedType, ulong layoutId) in variants)
        {
            Instruction mismatch = il.Create(OpCodes.Nop);
            EmitExactRuntimeTypeTest(module, il, closedType, mismatch);
            il.Emit(OpCodes.Ldc_I8, unchecked((long)layoutId));
            il.Emit(OpCodes.Ret);
            il.Append(mismatch);
        }
        EmitUnsupportedWovenLayout(module, il, type, "script packet");
        type.Methods.Add(getter);
    }

    private static void AddConstantProperty(
        ModuleDefinition module,
        TypeDefinition type,
        string name,
        ulong value,
        MethodReference identity
    )
    {
        if (
            type.Properties.Any(property => property.Name == name)
            || type.Methods.Any(method => method.Name == $"get_{name}")
        )
        {
            throw new WeaverException($"type '{type.FullName}' collides with Weaver-owned {name} metadata.");
        }
        var getter = new MethodDefinition(
            $"get_{name}",
            MethodAttributes.Public
                | MethodAttributes.Final
                | MethodAttributes.Virtual
                | MethodAttributes.HideBySig
                | MethodAttributes.NewSlot
                | MethodAttributes.SpecialName,
            identity.DeclaringType
        );
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldc_I8, unchecked((long)value));
        il.Emit(OpCodes.Newobj, identity);
        il.Emit(OpCodes.Ret);
        type.Methods.Add(getter);
        type.Properties.Add(
            new PropertyDefinition(name, PropertyAttributes.None, identity.DeclaringType) { GetMethod = getter }
        );
    }

    private static void AddDispatchedConstantProperty(
        ModuleDefinition module,
        TypeDefinition type,
        string name,
        IReadOnlyList<(TypeReference ClosedType, ulong Value)> variants,
        MethodReference identity
    )
    {
        if (variants.Count == 0)
            throw new ArgumentException(
                "A dispatched metadata property requires at least one variant.",
                nameof(variants)
            );
        if (
            type.Properties.Any(property => property.Name == name)
            || type.Methods.Any(method => method.Name == $"get_{name}")
        )
        {
            throw new WeaverException($"type '{type.FullName}' collides with Weaver-owned {name} metadata.");
        }
        var getter = new MethodDefinition(
            $"get_{name}",
            MethodAttributes.Public
                | MethodAttributes.Final
                | MethodAttributes.Virtual
                | MethodAttributes.HideBySig
                | MethodAttributes.NewSlot
                | MethodAttributes.SpecialName,
            identity.DeclaringType
        );
        ILProcessor il = getter.Body.GetILProcessor();
        foreach ((TypeReference closedType, ulong value) in variants)
        {
            Instruction mismatch = il.Create(OpCodes.Nop);
            EmitExactRuntimeTypeTest(module, il, closedType, mismatch);
            il.Emit(OpCodes.Ldc_I8, unchecked((long)value));
            il.Emit(OpCodes.Newobj, identity);
            il.Emit(OpCodes.Ret);
            il.Append(mismatch);
        }
        EmitUnsupportedWovenLayout(module, il, type, "reference");
        type.Methods.Add(getter);
        type.Properties.Add(
            new PropertyDefinition(name, PropertyAttributes.None, identity.DeclaringType) { GetMethod = getter }
        );
    }

    /// <summary>The constructor of one of the engine's reference identity types, taking the raw id.</summary>
    private static MethodReference ReferenceIdentityConstructor(ModuleDefinition module, string typeName) =>
        module.ImportReference(
            WeaveApi
                .ResolveEngineType(module, typeName, out _)
                .Methods.Single(method =>
                    method.IsConstructor
                    && method.Parameters.Count == 1
                    && method.Parameters[0].ParameterType.MetadataType == MetadataType.UInt64
                )
        );
}
