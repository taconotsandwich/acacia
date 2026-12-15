using System.Text;
using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void ValidateManifestTypesAgainstModule(
        ModuleDefinition module,
        CanonicalAssemblyMetadata manifest,
        IReadOnlyList<CanonicalTypeMetadata> inheritableBases
    )
    {
        foreach (
            CanonicalTypeMetadata type in manifest.ScriptTypes.Concat(manifest.ReferenceTypes).Concat(inheritableBases)
        )
        {
            ValidateTypeFullName(type.FullName, "ECS field manifest type fullName");
            foreach (CanonicalFixedField field in type.FixedFields)
                ValidateIdentifierMemberPath(field.MemberPath, type.FullName, "fixed field");
            foreach (CanonicalDynamicField field in type.DynamicFields)
                ValidateIdentifierMemberPath(field.MemberPath, type.FullName, "dynamic field");
            foreach (CanonicalAggregateField field in type.AggregateFields)
                ValidateIdentifierMemberPath(field.MemberPath, type.FullName, "aggregate field");
        }

        foreach (CanonicalReferenceContract contract in manifest.ReferenceContracts)
        {
            ValidateTypeFullName(contract.DeclaredType, "referenceContract declaredType");
            foreach (CanonicalReferenceImplementer implementer in contract.Implementers)
                ValidateTypeFullName(implementer.FullName, "reference implementer fullName");
        }

        ValidateReferenceTypeUnion(manifest.ReferenceTypes, manifest.ReferenceContracts);
        ValidateReferenceContractsAgainstIl(module, manifest.ReferenceTypes, manifest.ReferenceContracts);
    }

    private static void ValidateIdentifierMemberPath(IReadOnlyList<string> memberPath, string fullName, string role)
    {
        foreach (string segment in memberPath)
        {
            if (!IsValidIdentifierSegment(segment))
            {
                throw new WeaverException(
                    $"ECS {role} in {fullName} contains an invalid identifier memberPath segment "
                        + $"'{segment}'; every segment must name exactly one CLR field."
                );
            }
        }
    }

    private static bool IsValidIdentifierSegment(string segment)
    {
        if (segment.Length == 0 || !(segment[0] == '_' || char.IsLetter(segment[0])))
            return false;
        for (int index = 1; index < segment.Length; index++)
        {
            char character = segment[index];
            System.Globalization.UnicodeCategory category = char.GetUnicodeCategory(character);
            if (
                character != '_'
                && !char.IsLetterOrDigit(character)
                && category
                    is not System.Globalization.UnicodeCategory.ConnectorPunctuation
                        and not System.Globalization.UnicodeCategory.NonSpacingMark
                        and not System.Globalization.UnicodeCategory.SpacingCombiningMark
                        and not System.Globalization.UnicodeCategory.Format
            )
            {
                return false;
            }
        }
        return true;
    }

    private static void ValidateTypeFullName(string fullName, string site)
    {
        try
        {
            _ = CanonicalTypeNameParser.Parse(fullName);
        }
        catch (WeaverException)
        {
            throw new WeaverException($"{site} '{fullName}' must be a closed canonical CLR type name.");
        }
    }

    private static bool HasDirectReferenceRole(CanonicalDynamicField field) =>
        field.Kind switch
        {
            ScriptFieldTagContract.DynamicArrayKind
            or ScriptFieldTagContract.DynamicListKind
            or ScriptFieldTagContract.DynamicSetKind => field.ElementTag == ScriptFieldTagContract.ReferenceRid,
            ScriptFieldTagContract.DynamicDictionaryKind => field.ValueTag == ScriptFieldTagContract.ReferenceRid,
            _ => false,
        };

    private static bool ContainsSerializedReferenceRole(CanonicalDynamicField field) =>
        HasDirectReferenceRole(field)
        || field.ElementLayout.Any(leaf => leaf.Tag == ScriptFieldTagContract.ReferenceRid)
        || field.KeyLayout.Any(leaf => leaf.Tag == ScriptFieldTagContract.ReferenceRid)
        || field.ValueLayout.Any(leaf => leaf.Tag == ScriptFieldTagContract.ReferenceRid);

    private static void ValidateReferenceTypeUnion(
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes,
        IEnumerable<CanonicalReferenceContract> contracts
    )
    {
        var expected = contracts
            .SelectMany(contract => contract.Implementers)
            .Select(implementer => (implementer.FullName, implementer.TypeId))
            .ToHashSet();
        var actual = referenceTypes.Select(type => (type.FullName, type.TypeId)).ToHashSet();
        if (!expected.SetEquals(actual))
        {
            string expectedText = string.Join(
                ", ",
                expected.OrderBy(item => item.FullName, StringComparer.Ordinal).Select(item => item.FullName)
            );
            string actualText = string.Join(
                ", ",
                actual.OrderBy(item => item.FullName, StringComparer.Ordinal).Select(item => item.FullName)
            );
            throw new WeaverException(
                "ECS referenceTypes must exactly match the reference-contract implementer union; "
                    + $"expected [{expectedText}], actual [{actualText}]."
            );
        }
    }

    private static void ValidateReferenceContractsAgainstIl(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> referenceTypes,
        IEnumerable<CanonicalReferenceContract> contracts
    )
    {
        var implementations = new Dictionary<string, ResolvedManifestType>(StringComparer.Ordinal);

        foreach (CanonicalTypeMetadata referenceType in referenceTypes)
        {
            ResolvedManifestType woven = ResolveWovenManifestType(module, referenceType);
            ValidateReferenceImplementationShape(woven, referenceType.FullName);
            // A foreign implementation is woven as its local storage type, but the contract
            // holds the foreign type itself.
            implementations.Add(
                referenceType.FullName,
                IsForeignReferenceStorage(woven, referenceType)
                    ? ResolveManifestType(module, referenceType.FullName)
                    : woven
            );
        }

        foreach (
            CanonicalReferenceContract contract in contracts.OrderBy(
                contract => contract.DeclaredType,
                StringComparer.Ordinal
            )
        )
        {
            ResolvedManifestType declared = ResolveManifestType(module, contract.DeclaredType);
            if ((!declared.Definition.IsInterface && !declared.Definition.IsClass) || declared.Definition.IsValueType)
            {
                throw new WeaverException(
                    $"reference contract '{contract.DeclaredType}' resolves to "
                        + $"'{declared.ClosedType.FullName}', "
                        + "which is neither a class nor an interface."
                );
            }

            foreach (CanonicalReferenceImplementer listed in contract.Implementers)
            {
                ResolvedManifestType implementation = implementations[listed.FullName];
                if (!IsIlAssignableTo(implementation.ClosedType, declared.ClosedType))
                {
                    throw new WeaverException(
                        $"reference contract '{contract.DeclaredType}' lists implementation "
                            + $"'{listed.FullName}', but the shipped IL type is not assignable to the "
                            + "declared contract."
                    );
                }
            }
        }
    }

    private static void ValidateReferenceImplementationShape(
        ResolvedManifestType implementation,
        string manifestFullName
    )
    {
        TypeDefinition definition = implementation.Definition;
        if (!definition.IsClass || definition.IsValueType || definition.IsInterface)
        {
            throw new WeaverException($"reference implementation '{manifestFullName}' must be a class in shipped IL.");
        }
        if (definition.IsAbstract)
        {
            throw new WeaverException($"reference implementation '{manifestFullName}' must be concrete in shipped IL.");
        }
        if (ContainsOpenCecilType(implementation.ClosedType))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' contains open or unbound generic arguments in shipped "
                    + "IL."
            );
        }
        if (!definition.IsSerializable)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' is not [Serializable] in shipped IL."
            );
        }
        if (!IsFactoryAccessibleType(definition))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' is not accessible to its generated factory."
            );
        }
        bool hasFactoryConstructor = definition.Methods.Any(method =>
            method.IsConstructor
            && !method.IsStatic
            && method.Parameters.Count == 0
            && (method.IsPublic || method.IsAssembly || method.IsFamilyOrAssembly)
        );
        if (!hasFactoryConstructor)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' has no parameterless constructor "
                    + "accessible to its generated factory."
            );
        }
        if (DerivesFromFullName(definition, ComponentFullName) || DerivesFromFullName(definition, AcaciaScriptFullName))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' cannot derive from Component or AcaciaScript."
            );
        }
        if (ImplementsInterfaceFullName(definition, AcaciaReferenceObjectFullName))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' already implements "
                    + $"{AcaciaReferenceObjectFullName}; that runtime attachment contract is Weaver-owned "
                    + "and cannot be authored by game code."
            );
        }
    }
}
