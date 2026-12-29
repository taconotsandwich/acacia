using System.Security.Cryptography;
using Acacia.Shared;
using Acacia.Weaver.Passes;
using Mono.Cecil;

namespace Acacia.Weaver.ShippedMetadata;

public static partial class ShippedMetadataCompiler
{
    private const string ManifestTypeFullName = "Acacia.Generated.EcsFieldManifest";
    private const string ManifestFieldName = "Json";
    private const string BehaviorManifestTypeFullName = "Acacia.Generated.BehaviorManifest";
    private const string DataManifestTypeFullName = "Acacia.Generated.DataAssetManifest";
    private const string BehaviorTaskManifestTypeFullName = "Acacia.Generated.BehaviorTaskManifest";
    private const string ZoneSchemaManifestTypeFullName = "Acacia.Generated.ZoneSchemaManifest";
    internal static readonly string EmptyZoneSchemaManifest = $"{{\"schemaVersion\":{ManifestSchema},\"schemas\":[]}}";
    private const string EngineAssemblyName = "Acacia.Engine";
    private const string DescriptorManifestTypeFullName = ManagedTypeNames.GeneratedDescriptorManifest;
    private const string DescriptorManifestFieldName = "DescriptorManifestJsonLiteral";
    private const string WovenFieldsAttributeFullName = ManagedTypeNames.AcaciaWovenFieldsAttribute;

    public static ShippedAssemblyMetadata Extract(string assemblyPath) => Extract(assemblyPath, referencePaths: null);

    public static ShippedAssemblyMetadata Extract(string assemblyPath, IEnumerable<string>? referencePaths)
    {
        string fullPath = Path.GetFullPath(assemblyPath);
        if (!File.Exists(fullPath))
            throw new WeaverException($"shipped metadata assembly was not found: {fullPath}");

        byte[] snapshot = File.ReadAllBytes(fullPath);
        using var resolver = new WeaverAssemblyResolver(fullPath, referencePaths ?? []);
        var readerParameters = new ReaderParameters
        {
            ReadingMode = ReadingMode.Deferred,
            InMemory = true,
            AssemblyResolver = resolver,
            ReadSymbols = false,
        };
        using var stream = new MemoryStream(snapshot, writable: false);
        using AssemblyDefinition assembly = AssemblyDefinition.ReadAssembly(stream, readerParameters);
        if (!MarkerPass.TryGetVersion(assembly, out int version))
        {
            // The engine is never woven and declares no script types. It contributes
            // only the behavior tasks packages compile into it.
            if (assembly.Name.Name == EngineAssemblyName)
            {
                return new ShippedAssemblyMetadata(
                    assembly.Name.FullName,
                    assembly.MainModule.Mvid,
                    SHA256.HashData(snapshot),
                    fullPath,
                    new CanonicalAssemblyMetadata([], [], []),
                    $"{{\"schemaVersion\":{ManifestSchema},\"behaviors\":[]}}",
                    $"{{\"schemaVersion\":{ManifestSchema},\"types\":[]}}",
                    $"{{\"schemaVersion\":{ManifestSchema},\"components\":[]}}",
                    ReadBehaviorTaskManifest(assembly),
                    EmptyZoneSchemaManifest
                );
            }
            throw new WeaverException(
                $"shipped assembly '{assembly.Name.FullName}' is not woven; canonical metadata "
                    + "can only be emitted from the exact post-weave IL."
            );
        }
        if (version != Weaver.Version)
        {
            throw new WeaverException(
                $"shipped assembly '{assembly.Name.FullName}' carries "
                    + $"{MarkerPass.MarkerFullName}: unsupported version {version}; expected {Weaver.Version}."
            );
        }

        string manifestJson = ReadLiteral(
            assembly.MainModule,
            assembly.Name.FullName,
            ManifestTypeFullName,
            ManifestFieldName
        );
        CanonicalAssemblyMetadata canonical = ShippedMetadataCanonicalizer.Parse(manifestJson, assembly.Name.FullName);
        VerifyWovenMetadata(assembly.MainModule, assembly.Name.FullName, canonical);
        return new ShippedAssemblyMetadata(
            assembly.Name.FullName,
            assembly.MainModule.Mvid,
            SHA256.HashData(snapshot),
            fullPath,
            canonical,
            ReadLiteral(assembly.MainModule, assembly.Name.FullName, BehaviorManifestTypeFullName, ManifestFieldName),
            ReadLiteral(assembly.MainModule, assembly.Name.FullName, DataManifestTypeFullName, ManifestFieldName),
            ReadLiteral(
                assembly.MainModule,
                assembly.Name.FullName,
                DescriptorManifestTypeFullName,
                DescriptorManifestFieldName
            ),
            ReadBehaviorTaskManifest(assembly),
            ReadZoneSchemaManifest(assembly)
        );
    }

    private static string ReadBehaviorTaskManifest(AssemblyDefinition assembly) =>
        ReadLiteral(assembly.MainModule, assembly.Name.FullName, BehaviorTaskManifestTypeFullName, ManifestFieldName);

    private static string ReadZoneSchemaManifest(AssemblyDefinition assembly) =>
        assembly.MainModule.GetType(ZoneSchemaManifestTypeFullName) is null
            ? EmptyZoneSchemaManifest
            : ReadLiteral(
                assembly.MainModule,
                assembly.Name.FullName,
                ZoneSchemaManifestTypeFullName,
                ManifestFieldName
            );

    private static string ReadLiteral(
        ModuleDefinition module,
        string assemblyIdentity,
        string typeFullName,
        string fieldName
    )
    {
        TypeDefinition manifest = module.GetType(typeFullName)
            ?? throw new WeaverException(
                $"woven assembly '{assemblyIdentity}' does not contain {typeFullName}; "
                    + "its generated metadata was not retained in shipped IL."
            );
        FieldDefinition[] fields = manifest
            .Fields.Where(candidate => candidate.Name == fieldName && candidate.IsLiteral)
            .ToArray();
        if (fields.Length != 1)
        {
            throw new WeaverException(
                $"woven assembly '{assemblyIdentity}' must have exactly one literal "
                    + $"{typeFullName}.{fieldName} field; found {fields.Length}."
            );
        }
        FieldDefinition field = fields[0];
        return field.Constant as string
            ?? throw new WeaverException(
                $"woven assembly '{assemblyIdentity}' has a non-string " + $"{typeFullName}.{fieldName} constant."
            );
    }

    private static void VerifyWovenMetadata(
        ModuleDefinition module,
        string assemblyIdentity,
        CanonicalAssemblyMetadata canonical
    )
    {
        CanonicalTypeMetadata[] owners = canonical
            .ScriptTypes.Concat(canonical.ReferenceTypes)
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();
        var expectedAttributes = new Dictionary<TypeDefinition, HashSet<ulong>>();
        var signatures = new Dictionary<ulong, byte[]>();
        foreach (CanonicalTypeMetadata owner in owners)
        {
            TypeDefinition definition = ResolveManifestType(module, owner.FullName)
                ?? ResolveForeignReferenceStorage(module, owner)
                ?? throw new WeaverException(
                    $"manifest owner '{owner.FullName}' is absent from shipped assembly " + $"'{assemblyIdentity}'."
                );
            if (!expectedAttributes.TryGetValue(definition, out HashSet<ulong>? expectedTypeIds))
            {
                expectedTypeIds = [];
                expectedAttributes.Add(definition, expectedTypeIds);
            }
            if (!expectedTypeIds.Add(owner.TypeId))
                throw new WeaverException($"manifest repeats type ID 0x{owner.TypeId:X16}.");
            CustomAttribute[] attributes = definition
                .CustomAttributes.Where(attribute => attribute.AttributeType.FullName == WovenFieldsAttributeFullName)
                .ToArray();
            CustomAttribute[] matching = attributes
                .Where(attribute =>
                    attribute.ConstructorArguments.Count == 3
                    && attribute.ConstructorArguments[0].Value is ulong typeId
                    && typeId == owner.TypeId
                )
                .ToArray();
            if (matching.Length != 1)
            {
                throw new WeaverException(
                    $"shipped type '{owner.FullName}' must carry exactly one type-specific "
                        + $"{WovenFieldsAttributeFullName}; found {matching.Length}."
                );
            }
            CustomAttribute attribute = matching[0];
            if (
                attribute.ConstructorArguments[1].Value is not ulong actualFingerprint
                || attribute.ConstructorArguments[2].Value is not string actualTable
                || owner.TypeId == 0
                || actualFingerprint == 0
            )
            {
                throw new WeaverException($"shipped type '{owner.FullName}' has malformed woven metadata.");
            }
            if (actualFingerprint != owner.LayoutFingerprint)
            {
                throw new WeaverException(
                    $"shipped type '{owner.FullName}' layout fingerprint mismatch: woven IL has "
                        + $"0x{actualFingerprint:X16}, canonical manifest computes "
                        + $"0x{owner.LayoutFingerprint:X16}."
                );
            }
            if (!string.Equals(actualTable, owner.WovenFieldTable, StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"shipped type '{owner.FullName}' woven field table disagrees with its "
                        + "canonical manifest layout."
                );
            }
            if (signatures.TryGetValue(owner.LayoutFingerprint, out byte[]? existing))
            {
                if (!existing.AsSpan().SequenceEqual(owner.LayoutSignature))
                {
                    throw new WeaverException(
                        $"shipped assembly '{assemblyIdentity}' contains distinct layouts at "
                            + $"fingerprint 0x{owner.LayoutFingerprint:X16}."
                    );
                }
            }
            else
            {
                signatures.Add(owner.LayoutFingerprint, owner.LayoutSignature);
            }
        }

        foreach (TypeDefinition type in AllTypes(module.Types))
        {
            CustomAttribute[] attributes = type
                .CustomAttributes.Where(attribute => attribute.AttributeType.FullName == WovenFieldsAttributeFullName)
                .ToArray();
            // An abstract base is woven for the scripts deriving from it, but ships no layout.
            if (attributes.Length == 0 || type.IsAbstract)
                continue;
            if (!expectedAttributes.TryGetValue(type, out HashSet<ulong>? expectedTypeIds))
            {
                throw new WeaverException(
                    $"shipped type '{type.FullName}' carries woven field metadata but is absent "
                        + "from the canonical ECS field manifest."
                );
            }
            if (
                attributes.Length != expectedTypeIds.Count
                || attributes.Any(attribute =>
                    attribute.ConstructorArguments.Count != 3
                    || attribute.ConstructorArguments[0].Value is not ulong typeId
                    || !expectedTypeIds.Contains(typeId)
                )
            )
            {
                throw new WeaverException(
                    $"shipped type '{type.FullName}' carries an unexpected or malformed woven "
                        + "field metadata identity."
                );
            }
        }
    }

    private static TypeDefinition? ResolveManifestType(ModuleDefinition module, string fullName)
    {
        (string definitionName, int arity) = ManifestDefinitionIdentity(fullName);
        return AllTypes(module.Types)
            .SingleOrDefault(type =>
            {
                string candidate = type.FullName.Replace('/', '.');
                int tick;
                while ((tick = candidate.IndexOf('`')) >= 0)
                {
                    int end = tick + 1;
                    while (end < candidate.Length && char.IsDigit(candidate[end]))
                        end++;
                    candidate = candidate.Remove(tick, end - tick);
                }
                return type.GenericParameters.Count == arity
                    && string.Equals(candidate, definitionName, StringComparison.Ordinal);
            });
    }

    /// <summary>
    /// The storage class this assembly generated for <paramref name="owner"/> when it is a
    /// reference implementation declared by another assembly: the woven metadata sits there.
    /// </summary>
    private static TypeDefinition? ResolveForeignReferenceStorage(
        ModuleDefinition module,
        CanonicalTypeMetadata owner
    ) =>
        owner.IsReferenceType
            ? module.GetType(
                GeneratedTypeNaming.ForeignReferenceStorageNamespace,
                GeneratedTypeNaming.ForeignReferenceStorageName(owner.TypeId)
            )
            : null;

    private static (string DefinitionName, int Arity) ManifestDefinitionIdentity(string fullName)
    {
        var definition = new System.Text.StringBuilder(fullName.Length);
        int depth = 0;
        int arity = 0;
        for (int index = 0; index < fullName.Length; index++)
        {
            char character = fullName[index];
            if (character == '<')
            {
                if (depth == 0)
                    arity++;
                depth++;
                continue;
            }
            if (character == '>')
            {
                depth--;
                if (depth < 0)
                    throw new WeaverException($"invalid manifest type identity '{fullName}'.");
                continue;
            }
            if (depth == 1 && character == ',')
                arity++;
            if (depth == 0)
                definition.Append(character == '+' ? '.' : character);
        }
        if (depth != 0)
            throw new WeaverException($"invalid manifest type identity '{fullName}'.");
        return (definition.ToString(), arity);
    }

    private static IEnumerable<TypeDefinition> AllTypes(IEnumerable<TypeDefinition> roots)
    {
        foreach (TypeDefinition root in roots)
        {
            yield return root;
            foreach (TypeDefinition nested in AllTypes(root.NestedTypes))
                yield return nested;
        }
    }
}
