using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static ResolvedManifestType ResolveManifestType(
        ModuleDefinition module,
        string fullName)
    {
        CanonicalTypeName syntax = CanonicalTypeNameParser.Parse(fullName);
        TypeReference? intrinsic = syntax.DefinitionName switch
        {
            "System.Boolean" => module.TypeSystem.Boolean,
            "System.Byte" => module.TypeSystem.Byte,
            "System.SByte" => module.TypeSystem.SByte,
            "System.Char" => module.TypeSystem.Char,
            "System.Int16" => module.TypeSystem.Int16,
            "System.UInt16" => module.TypeSystem.UInt16,
            "System.Int32" => module.TypeSystem.Int32,
            "System.UInt32" => module.TypeSystem.UInt32,
            "System.Int64" => module.TypeSystem.Int64,
            "System.UInt64" => module.TypeSystem.UInt64,
            "System.Single" => module.TypeSystem.Single,
            "System.Double" => module.TypeSystem.Double,
            "System.String" => module.TypeSystem.String,
            "System.Object" => module.TypeSystem.Object,
            _ => null,
        };
        if (intrinsic is not null && syntax.TypeArguments.Count == 0)
        {
            TypeDefinition definition = intrinsic.Resolve() ?? throw new WeaverException(
                $"intrinsic canonical type '{fullName}' cannot be resolved from the shipped IL.");
            return new ResolvedManifestType(definition, module.ImportReference(intrinsic));
        }
        var modules = new List<ModuleDefinition> { module };
        foreach (AssemblyNameReference reference in module.AssemblyReferences)
        {
            try
            {
                modules.Add(module.AssemblyResolver.Resolve(reference).MainModule);
            }
            catch (AssemblyResolutionException)
            {
                continue;
            }
        }

        ResolvedManifestType? found = null;
        foreach (ModuleDefinition candidateModule in modules)
        {
            TypeDefinition? definition = candidateModule.GetTypes().FirstOrDefault(type =>
                string.Equals(
                    CanonicalCecilDefinitionName(type),
                    syntax.DefinitionName,
                    StringComparison.Ordinal) &&
                TotalGenericArity(type) == syntax.TypeArguments.Count);
            if (definition is null)
                continue;
            TypeReference closed = CloseManifestType(module, definition, syntax.TypeArguments);
            var candidate = new ResolvedManifestType(definition, closed);
            if (found is not null &&
                found.Definition.Module.Assembly.FullName != definition.Module.Assembly.FullName)
            {
                throw new WeaverException(
                    $"reference contract type '{fullName}' is ambiguous between assemblies " +
                    $"'{found.Definition.Module.Assembly.Name.Name}' and " +
                    $"'{definition.Module.Assembly.Name.Name}'.");
            }
            found = candidate;
        }

        return found ?? throw new WeaverException(
            $"reference contract type '{fullName}' is absent from the shipped IL and its references.");
    }

    private static TypeDefinition ResolveLocalManifestTypeDefinition(
        ModuleDefinition module,
        ManifestType manifestType) =>
        ResolveWovenManifestType(module, manifestType).Definition;

    /// <summary>True when <paramref name="woven"/> is the generated storage of a foreign implementation.</summary>
    private static bool IsForeignReferenceStorage(ResolvedManifestType woven, ManifestType manifestType) =>
        woven.Definition.Namespace == ManagedTypeNames.ForeignReferenceStorageNamespace &&
        woven.Definition.Name == ManagedTypeNames.ForeignReferenceStorageName(manifestType.TypeId);

    /// <summary>
    /// The type in <paramref name="module"/> that the Weaver weaves for <paramref name="manifestType"/>:
    /// the type itself when the module declares it, otherwise the storage class the generator
    /// emitted for an implementation declared in another assembly. That class carries the
    /// foreign type's public fields under the foreign type's identity.
    /// </summary>
    private static ResolvedManifestType ResolveWovenManifestType(
        ModuleDefinition module,
        ManifestType manifestType)
    {
        ResolvedManifestType resolved = ResolveManifestType(module, manifestType.FullName);
        if (resolved.Definition.Module == module)
            return resolved;
        TypeDefinition? storage = module.GetType(
            ManagedTypeNames.ForeignReferenceStorageNamespace,
            ManagedTypeNames.ForeignReferenceStorageName(manifestType.TypeId));
        if (storage is null)
        {
            throw new WeaverException(
                $"ECS type '{manifestType.FullName}' is not local to assembly " +
                $"'{module.Assembly.Name.Name}', which has no generated storage type " +
                $"'{ManagedTypeNames.ForeignReferenceStorageNamespace}." +
                $"{ManagedTypeNames.ForeignReferenceStorageName(manifestType.TypeId)}' for it.");
        }
        return new ResolvedManifestType(storage, storage);
    }

    private static TypeReference CloseManifestType(
        ModuleDefinition targetModule,
        TypeDefinition definition,
        IReadOnlyList<CanonicalTypeName> arguments)
    {
        TypeReference imported = definition.Module == targetModule
            ? definition
            : targetModule.ImportReference(definition);
        if (arguments.Count == 0)
            return imported;
        if (TotalGenericArity(definition) != arguments.Count)
        {
            throw new WeaverException(
                $"canonical generic type '{definition.FullName}' has mismatched arity.");
        }
        var instance = new GenericInstanceType(imported);
        foreach (CanonicalTypeName argument in arguments)
        {
            ResolvedManifestType resolved = ResolveManifestType(
                targetModule,
                argument.ToString());
            TypeReference value = resolved.ClosedType;
            for (int rank = 0; rank < argument.ArrayDepth; rank++)
                value = new ArrayType(value);
            instance.GenericArguments.Add(value);
        }
        return instance;
    }

    private static string CanonicalCecilTypeName(TypeDefinition type) =>
        type.FullName.Replace('/', '.');

    private static string CanonicalCecilDefinitionName(TypeDefinition type)
    {
        string name = type.FullName.Replace('/', '.');
        int tick;
        while ((tick = name.IndexOf('`')) >= 0)
        {
            int end = tick + 1;
            while (end < name.Length && char.IsDigit(name[end]))
                end++;
            name = name.Remove(tick, end - tick);
        }
        return name;
    }

    private static int TotalGenericArity(TypeDefinition type)
        => type.GenericParameters.Count;

    private static bool ContainsOpenCecilType(TypeReference type)
    {
        if (type is GenericParameter)
            return true;
        if (type is ArrayType array)
            return ContainsOpenCecilType(array.ElementType);
        if (type is GenericInstanceType instance)
            return instance.GenericArguments.Any(ContainsOpenCecilType);
        TypeDefinition? definition = SafeResolve(type);
        return definition is not null && definition.HasGenericParameters;
    }

    private sealed record ResolvedManifestType(
        TypeDefinition Definition,
        TypeReference ClosedType);

    private sealed record CanonicalTypeName(
        string DefinitionName,
        IReadOnlyList<CanonicalTypeName> TypeArguments,
        int ArrayDepth,
        string Text)
    {
        public override string ToString() => Text;
    }

    private sealed class CanonicalTypeNameParser
    {
        private readonly string _text;
        private int _index;

        private CanonicalTypeNameParser(string text)
        {
            _text = text;
        }

        internal static CanonicalTypeName Parse(string text)
        {
            if (string.IsNullOrWhiteSpace(text))
                throw new WeaverException("canonical type name is empty");
            var parser = new CanonicalTypeNameParser(text);
            CanonicalTypeName result = parser.ParseType();
            if (parser._index != text.Length)
                parser.Invalid();
            return result;
        }

        private CanonicalTypeName ParseType()
        {
            int start = _index;
            var segments = new List<string>();
            var arguments = new List<CanonicalTypeName>();
            ParseSegment(segments, arguments);
            while (Take('.'))
                ParseSegment(segments, arguments);
            int arrayDepth = 0;
            while (Take('['))
            {
                if (!Take(']'))
                    Invalid();
                arrayDepth++;
            }
            return new CanonicalTypeName(
                string.Join(".", segments),
                arguments,
                arrayDepth,
                _text.Substring(start, _index - start));
        }

        private void ParseSegment(
            List<string> segments,
            List<CanonicalTypeName> arguments)
        {
            int start = _index;
            if (_index >= _text.Length ||
                !(_text[_index] == '_' || char.IsLetter(_text[_index])))
            {
                Invalid();
            }
            _index++;
            while (_index < _text.Length)
            {
                char character = _text[_index];
                System.Globalization.UnicodeCategory category =
                    char.GetUnicodeCategory(character);
                if (character != '_' &&
                    !char.IsLetterOrDigit(character) &&
                    category is not System.Globalization.UnicodeCategory.ConnectorPunctuation and
                        not System.Globalization.UnicodeCategory.NonSpacingMark and
                        not System.Globalization.UnicodeCategory.SpacingCombiningMark and
                        not System.Globalization.UnicodeCategory.Format)
                {
                    break;
                }
                _index++;
            }
            string segment = _text.Substring(start, _index - start);
            if (!IsValidIdentifierSegment(segment))
                Invalid();
            segments.Add(segment);
            if (!Take('<'))
                return;
            arguments.Add(ParseType());
            while (Take(','))
                arguments.Add(ParseType());
            if (!Take('>'))
                Invalid();
        }

        private bool Take(char expected)
        {
            if (_index >= _text.Length || _text[_index] != expected)
                return false;
            _index++;
            return true;
        }

        private void Invalid() => throw new WeaverException(
            $"invalid canonical type name '{_text}' at offset {_index}");
    }

    private static bool HasGenericTypeContext(TypeDefinition type)
    {
        for (TypeDefinition? current = type; current is not null; current = current.DeclaringType)
        {
            if (current.HasGenericParameters)
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsFactoryAccessibleType(TypeDefinition type)
    {
        for (TypeDefinition? current = type; current is not null; current = current.DeclaringType)
        {
            if (!current.IsNested)
            {
                continue;
            }
            if (!current.IsNestedPublic &&
                !current.IsNestedAssembly &&
                !current.IsNestedFamilyOrAssembly)
            {
                return false;
            }
        }
        return true;
    }

    private static bool DerivesFromFullName(TypeDefinition type, string baseFullName)
    {
        for (TypeDefinition? current = type; current is not null; current = SafeResolve(current.BaseType))
        {
            if (IsExactEngineType(current, baseFullName))
            {
                return true;
            }
        }
        return false;
    }

    private static bool IsIlAssignableTo(TypeReference implementation, TypeReference declared)
    {
        string declaredName = CanonicalClosedCecilTypeName(declared);
        var pending = new Queue<TypeReference>();
        var visited = new HashSet<string>(StringComparer.Ordinal);
        pending.Enqueue(implementation);
        while (pending.Count > 0)
        {
            TypeReference current = pending.Dequeue();
            string currentName = CanonicalClosedCecilTypeName(current);
            if (!visited.Add(currentName))
                continue;
            if (string.Equals(currentName, declaredName, StringComparison.Ordinal))
                return true;
            TypeDefinition? definition = SafeResolve(current);
            if (definition is null)
                continue;
            GenericInstanceType? context = current as GenericInstanceType;
            foreach (InterfaceImplementation @interface in definition.Interfaces)
                pending.Enqueue(InflateTypeReference(@interface.InterfaceType, context));
            if (definition.BaseType is not null)
                pending.Enqueue(InflateTypeReference(definition.BaseType, context));
        }
        return false;
    }

    private static TypeReference InflateTypeReference(
        TypeReference type,
        GenericInstanceType? context)
    {
        if (type is GenericParameter parameter &&
            parameter.Type == GenericParameterType.Type &&
            context is not null &&
            parameter.Position < context.GenericArguments.Count)
        {
            return context.GenericArguments[parameter.Position];
        }
        if (type is ArrayType array)
            return new ArrayType(InflateTypeReference(array.ElementType, context), array.Rank);
        if (type is GenericInstanceType instance)
        {
            var inflated = new GenericInstanceType(instance.ElementType);
            foreach (TypeReference argument in instance.GenericArguments)
                inflated.GenericArguments.Add(InflateTypeReference(argument, context));
            return inflated;
        }
        return type;
    }

    private static string CanonicalClosedCecilTypeName(TypeReference type)
    {
        if (type is ArrayType array)
            return CanonicalClosedCecilTypeName(array.ElementType) + "[]";
        if (type is GenericParameter parameter)
            return parameter.Name;
        if (type is GenericInstanceType instance)
        {
            TypeDefinition? definition = SafeResolve(instance.ElementType);
            string baseName = definition is null
                ? StripCecilGenericArity(instance.ElementType.FullName.Replace('/', '.'))
                : CanonicalCecilDefinitionName(definition);
            return baseName + "<" + string.Join(",", instance.GenericArguments
                .Select(CanonicalClosedCecilTypeName)) + ">";
        }
        TypeDefinition? resolved = SafeResolve(type);
        return resolved is null
            ? StripCecilGenericArity(type.FullName.Replace('/', '.'))
            : CanonicalCecilDefinitionName(resolved);
    }

    private static string StripCecilGenericArity(string name)
    {
        int tick;
        while ((tick = name.IndexOf('`')) >= 0)
        {
            int end = tick + 1;
            while (end < name.Length && char.IsDigit(name[end]))
                end++;
            name = name.Remove(tick, end - tick);
        }
        return name;
    }

    private static bool ImplementsInterfaceFullName(TypeDefinition type, string interfaceFullName)
    {
        for (TypeDefinition? current = type; current is not null; current = SafeResolve(current.BaseType))
        {
            if (current.Interfaces.Any(@interface =>
                    InterfaceExtends(
                        @interface.InterfaceType,
                        interfaceFullName,
                        new HashSet<string>(StringComparer.Ordinal))))
            {
                return true;
            }
        }
        return false;
    }

    private static bool InterfaceExtends(
        TypeReference candidate,
        string targetFullName,
        HashSet<string> visited)
    {
        if (IsExactEngineType(candidate, targetFullName))
        {
            return true;
        }
        TypeDefinition? definition = SafeResolve(candidate);
        string candidateKey =
            (definition?.Module.Assembly.Name.Name ?? candidate.Scope?.Name ?? string.Empty) +
            ":" + candidate.FullName;
        if (!visited.Add(candidateKey))
        {
            return false;
        }
        return definition is not null && definition.Interfaces.Any(@interface =>
            InterfaceExtends(@interface.InterfaceType, targetFullName, visited));
    }

    private static void ValidateStoredPaths(
        string fullName,
        IReadOnlyList<ManifestField> fixedFields,
        IReadOnlyList<ManifestDynamicField> dynamicFields)
    {
        (string Path, string Owner)[] paths = fixedFields
                .Select(field => (Path: field.Name, Owner: field.Name))
                .Concat(dynamicFields.Select(field =>
                    (Path: field.Name, Owner: field.Name)))
                .ToArray();
        string? reserved = paths
            .Select(candidate => candidate.Path)
            .FirstOrDefault(UsesReservedScriptMetadataPath);
        if (reserved is not null)
        {
            throw new WeaverException(
                $"ECS stored fields in {fullName} contain path '{reserved}' in the " +
                $"reserved script metadata namespace '{ReservedScriptMetadataPath}'.");
        }
        ValidateAcceptedPaths(
            paths,
            $"ECS stored fields in {fullName}",
            rejectPrefixes: true);
    }

}
