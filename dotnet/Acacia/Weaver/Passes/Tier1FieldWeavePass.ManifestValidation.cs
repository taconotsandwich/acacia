using System.Text;
using System.Text.Json;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static void ValidateReplicationPolicy(
        string owner,
        string field,
        bool isReferenceType,
        bool replicated,
        bool predict,
        bool interpolate,
        byte? typeTag)
    {
        if (interpolate && typeTag is not (0 or 3 or >= 8 and <= 11))
            throw new WeaverException($"ECS field '{owner}.{field}' interpolation requires fixed float, vector, or quaternion storage.");
        if ((predict || interpolate) && !replicated)
        {
            throw new WeaverException(
                $"ECS field '{owner}.{field}' enables prediction or interpolation without replication.");
        }
        if (isReferenceType && replicated)
        {
            throw new WeaverException(
                $"ECS reference field '{owner}.{field}' cannot declare owner replication policy.");
        }
    }

    private static void RequireExactProperties(
        JsonElement element,
        string site,
        params string[] expectedProperties) =>
        RequireProperties(element, site, [], expectedProperties);

    /// <summary>
    /// Require every one of <paramref name="expectedProperties"/> once, allow each of
    /// <paramref name="optionalProperties"/> once, and reject any other property.
    /// </summary>
    private static void RequireProperties(
        JsonElement element,
        string site,
        string[] optionalProperties,
        params string[] expectedProperties)
    {
        if (element.ValueKind != JsonValueKind.Object)
        {
            throw new WeaverException($"{site} must be a JSON object.");
        }
        string[] allowedProperties = [.. expectedProperties, .. optionalProperties];
        var allowed = new HashSet<string>(allowedProperties, StringComparer.Ordinal);
        var actual = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonProperty property in element.EnumerateObject())
        {
            if (!actual.Add(property.Name))
            {
                throw new WeaverException(
                    $"{site} repeats property '{property.Name}'; v1 schema requires exact, " +
                    "duplicate-free objects.");
            }
            if (!allowed.Contains(property.Name))
            {
                throw new WeaverException(
                    $"{site} contains unexpected property '{property.Name}'; v1 schema " +
                    $"allows exactly: {string.Join(", ", allowedProperties)}.");
            }
        }
        string? missing = expectedProperties.FirstOrDefault(property => !actual.Contains(property));
        if (missing is not null)
        {
            throw new WeaverException($"{site} is missing required property '{missing}'.");
        }
    }

    private static byte ReadByteProperty(
        JsonElement element,
        string propertyName,
        string site)
    {
        JsonElement property = element.GetProperty(propertyName);
        if (property.ValueKind != JsonValueKind.Number ||
            !property.TryGetInt32(out int value) || value is < byte.MinValue or > byte.MaxValue)
        {
            throw new WeaverException(
                $"{site} property '{propertyName}' must be an integer from 0 through 255.");
        }
        return checked((byte)value);
    }

    private static int ReadInt32Property(
        JsonElement element,
        string propertyName,
        string site)
    {
        JsonElement property = element.GetProperty(propertyName);
        if (property.ValueKind != JsonValueKind.Number || !property.TryGetInt32(out int value))
        {
            throw new WeaverException(
                $"{site} property '{propertyName}' must be a signed 32-bit integer.");
        }
        return value;
    }

    private static JsonElement ReadRequiredArray(
        JsonElement element,
        string propertyName,
        string site)
    {
        JsonElement property = element.GetProperty(propertyName);
        if (property.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"{site} property '{propertyName}' must be an array.");
        }
        return property;
    }

    private static IReadOnlyList<string> ReadMemberPath(
        JsonElement element, string fullName, string role)
    {
        if (!element.TryGetProperty("memberPath", out JsonElement pathElement) ||
            pathElement.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"ECS {role} in {fullName} is missing memberPath; v1 schema requires an " +
                "exact CLR member path.");
        }

        var path = new List<string>();
        foreach (JsonElement segmentElement in pathElement.EnumerateArray())
        {
            string? segment = segmentElement.GetString();
            if (string.IsNullOrEmpty(segment) ||
                segment.Contains(".", StringComparison.Ordinal) ||
                !IsValidIdentifierSegment(segment))
            {
                throw new WeaverException(
                    $"ECS {role} in {fullName} contains an empty or dot-qualified memberPath " +
                    "segment; every segment must name exactly one CLR field.");
            }
            path.Add(segment);
        }

        if (path.Count == 0)
        {
            throw new WeaverException(
                $"ECS {role} in {fullName} has an empty memberPath.");
        }
        return path;
    }

    private static bool IsValidIdentifierSegment(string segment)
    {
        if (segment.Length == 0 || !(segment[0] == '_' || char.IsLetter(segment[0])))
            return false;
        for (int index = 1; index < segment.Length; index++)
        {
            char character = segment[index];
            System.Globalization.UnicodeCategory category = char.GetUnicodeCategory(character);
            if (character != '_' &&
                !char.IsLetterOrDigit(character) &&
                category is not System.Globalization.UnicodeCategory.ConnectorPunctuation and
                    not System.Globalization.UnicodeCategory.NonSpacingMark and
                    not System.Globalization.UnicodeCategory.SpacingCombiningMark and
                    not System.Globalization.UnicodeCategory.Format)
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
            throw new WeaverException(
                $"{site} '{fullName}' must be a closed canonical CLR type name.");
        }
    }

    private static void ValidateManifestMemberName(
        string fullName,
        string role,
        string name,
        IReadOnlyList<string> memberPath)
    {
        string expected = string.Join(".", memberPath);
        if (!string.Equals(name, expected, StringComparison.Ordinal))
        {
            throw new WeaverException(
                $"ECS {role} in {fullName} has name '{name}', but v1 schema requires name " +
                $"to equal its exact memberPath '{expected}'. The generated manifest and compiled " +
                "assembly are out of step; rebuild.");
        }
    }

    private static IReadOnlyList<ManifestLayoutLeaf> ReadAggregateLayout(
        JsonElement fieldElement,
        string propertyName,
        string fullName,
        string fieldName,
        Dictionary<string, ManifestReferenceContract> referenceContracts,
        List<string> ridSites)
    {
        if (!fieldElement.TryGetProperty(propertyName, out JsonElement layoutElement) ||
            layoutElement.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"ECS dynamic field in {fullName} is missing {propertyName}; v1 schema requires " +
                "all aggregate role layouts to be explicit arrays.");
        }

        var layout = new List<ManifestLayoutLeaf>();
        foreach (JsonElement leafElement in layoutElement.EnumerateArray())
        {
            RequireProperties(
                leafElement,
                $"ECS {propertyName} leaf in {fullName}",
                ["formerNames"],
                "path",
                "tag",
                "referenceContract");
            string pathText = leafElement.GetProperty("path").GetString()
                ?? throw new WeaverException(
                    $"ECS {propertyName} leaf in {fullName} is missing path.");
            string[] path = pathText.Split('.');
            if (path.Length == 0 || path.Any(string.IsNullOrEmpty))
            {
                throw new WeaverException(
                    $"ECS {propertyName} leaf in {fullName} has invalid dotted path '{pathText}'.");
            }
            byte tag = ReadByteProperty(
                leafElement,
                "tag",
                $"ECS {propertyName} leaf '{pathText}' in {fullName}");
            if (tag > SerializedReferenceRidTypeTag || tag == AggregateCollectionTypeTag)
            {
                throw new WeaverException(
                    $"ECS {propertyName} leaf '{pathText}' in {fullName} carries unsupported tag " +
                    $"{tag}; aggregate layout leaves allow tags 0 through {WorldRefTypeTag} or " +
                    $"RID tag {SerializedReferenceRidTypeTag} only.");
            }
            ManifestReferenceContract? referenceContract = ParseReferenceContract(
                leafElement.GetProperty("referenceContract"),
                tag == SerializedReferenceRidTypeTag,
                referenceContracts,
                $"ECS {propertyName} leaf '{pathText}' in {fullName}");
            if (tag == SerializedReferenceRidTypeTag)
            {
                ridSites.Add($"{fullName}.{fieldName}:{propertyName}:{pathText}");
            }
            layout.Add(new ManifestLayoutLeaf(
                path,
                tag,
                referenceContract));
        }
        ValidateAggregateLayoutPaths(layout, propertyName, fullName);
        return layout;
    }

    private static void ValidateAggregateLayoutPaths(
        IReadOnlyList<ManifestLayoutLeaf> layout,
        string propertyName,
        string fullName)
    {
        ValidateAcceptedPaths(
            layout.Select(leaf =>
                (Path: string.Join(".", leaf.Path), Owner: string.Join(".", leaf.Path))),
            $"ECS {propertyName} in {fullName}",
            rejectPrefixes: true);
    }

    private static ManifestReferenceContract? ParseReferenceContract(
        JsonElement element,
        bool required,
        Dictionary<string, ManifestReferenceContract> registry,
        string site)
    {
        if (!required)
        {
            if (element.ValueKind != JsonValueKind.Null)
            {
                throw new WeaverException(
                    $"{site} non-RID role requires a null referenceContract.");
            }
            return null;
        }
        if (element.ValueKind != JsonValueKind.Object)
        {
            throw new WeaverException(
                $"{site} RID role requires a referenceContract object.");
        }

        RequireExactProperties(
            element,
            $"{site} referenceContract",
            "declaredType",
            "implementers");
        string declaredType = element.GetProperty("declaredType").GetString()
            ?? throw new WeaverException(
                $"{site} referenceContract is missing declaredType.");
        ValidateTypeFullName(declaredType, $"{site} referenceContract declaredType");
        JsonElement implementerElements = element.GetProperty("implementers");
        if (implementerElements.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException(
                $"{site} referenceContract implementers must be an array.");
        }

        var implementers = new List<ManifestReferenceImplementer>();
        var ids = new HashSet<ulong>();
        string? previousFullName = null;
        foreach (JsonElement implementerElement in implementerElements.EnumerateArray())
        {
            RequireExactProperties(
                implementerElement,
                $"{site} reference implementer",
                "fullName",
                "typeId");
            string fullName = implementerElement.GetProperty("fullName").GetString()
                ?? throw new WeaverException(
                    $"{site} reference implementer is missing fullName.");
            ValidateTypeFullName(fullName, $"{site} reference implementer fullName");
            if (previousFullName is not null &&
                string.CompareOrdinal(previousFullName, fullName) >= 0)
            {
                throw new WeaverException(
                    $"{site} reference implementers must be in strict ordinal fullName order.");
            }
            previousFullName = fullName;
            JsonElement typeIdElement = implementerElement.GetProperty("typeId");
            if (typeIdElement.ValueKind != JsonValueKind.Number ||
                !typeIdElement.TryGetUInt64(out ulong typeId))
            {
                throw new WeaverException(
                    $"{site} reference implementer '{fullName}' requires an unsigned 64-bit typeId.");
            }
            ulong expectedTypeId = Acacia.Weaver.XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
            if (typeId != expectedTypeId)
            {
                throw new WeaverException(
                    $"{site} reference implementer '{fullName}' has noncanonical typeId " +
                    $"0x{typeId:X16}; expected xxHash64 0x{expectedTypeId:X16}.");
            }
            if (!ids.Add(typeId))
            {
                throw new WeaverException(
                    $"{site} repeats reference implementer typeId 0x{typeId:X16}.");
            }
            implementers.Add(new ManifestReferenceImplementer(fullName, typeId));
        }

        var contract = new ManifestReferenceContract(declaredType, implementers);
        if (registry.TryGetValue(declaredType, out ManifestReferenceContract? existing))
        {
            bool same = existing.Implementers.Count == implementers.Count &&
                existing.Implementers.Zip(implementers).All(pair =>
                    pair.First.FullName == pair.Second.FullName &&
                    pair.First.TypeId == pair.Second.TypeId);
            if (!same)
            {
                throw new WeaverException(
                    $"reference contract '{declaredType}' has inconsistent implementer sets.");
            }
            return existing;
        }
        registry.Add(declaredType, contract);
        return contract;
    }

    private static void ValidateReferenceDefault(
        JsonElement value,
        bool isReference,
        string site,
        bool requireNull)
    {
        if (!isReference)
        {
            return;
        }
        bool isZero = value.ValueKind == JsonValueKind.Number &&
            value.TryGetUInt64(out ulong number) && number == 0;
        if (value.ValueKind != JsonValueKind.Null && (requireNull || !isZero))
        {
            throw new WeaverException(
                $"{site} reference declaration default must be null.");
        }
    }

    private static bool HasDirectReferenceRole(ManifestDynamicField field) => field.Kind switch
    {
        DynamicArrayKind or DynamicListKind or DynamicSetKind =>
            field.ElementTag == SerializedReferenceRidTypeTag,
        DynamicDictionaryKind => field.ValueTag == SerializedReferenceRidTypeTag,
        _ => false,
    };

    private static bool ContainsSerializedReferenceRole(ManifestDynamicField field) =>
        HasDirectReferenceRole(field) ||
        field.ElementLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag) ||
        field.KeyLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag) ||
        field.ValueLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag);

    private static void ValidateReferenceTypeUnion(
        IReadOnlyList<ManifestType> referenceTypes,
        IEnumerable<ManifestReferenceContract> contracts)
    {
        var expected = contracts
            .SelectMany(contract => contract.Implementers)
            .Select(implementer => (implementer.FullName, implementer.TypeId))
            .ToHashSet();
        var actual = referenceTypes
            .Select(type => (type.FullName, type.TypeId))
            .ToHashSet();
        if (!expected.SetEquals(actual))
        {
            string expectedText = string.Join(
                ", ",
                expected.OrderBy(item => item.FullName, StringComparer.Ordinal)
                    .Select(item => item.FullName));
            string actualText = string.Join(
                ", ",
                actual.OrderBy(item => item.FullName, StringComparer.Ordinal)
                    .Select(item => item.FullName));
            throw new WeaverException(
                "ECS referenceTypes must exactly match the reference-contract implementer union; " +
                $"expected [{expectedText}], actual [{actualText}].");
        }
    }

    private static void ValidateReferenceContractsAgainstIl(
        ModuleDefinition module,
        IReadOnlyList<ManifestType> referenceTypes,
        IEnumerable<ManifestReferenceContract> contracts)
    {
        var implementations = new Dictionary<string, ResolvedManifestType>(StringComparer.Ordinal);

        foreach (ManifestType referenceType in referenceTypes)
        {
            ResolvedManifestType woven = ResolveWovenManifestType(module, referenceType);
            ValidateReferenceImplementationShape(woven, referenceType.FullName);
            // A foreign implementation is woven as its local storage type, but the contract
            // holds the foreign type itself.
            implementations.Add(
                referenceType.FullName,
                IsForeignReferenceStorage(woven, referenceType)
                    ? ResolveManifestType(module, referenceType.FullName)
                    : woven);
        }

        foreach (ManifestReferenceContract contract in contracts
                     .OrderBy(contract => contract.DeclaredType, StringComparer.Ordinal))
        {
            ResolvedManifestType declared = ResolveManifestType(module, contract.DeclaredType);
            if ((!declared.Definition.IsInterface && !declared.Definition.IsClass) ||
                declared.Definition.IsValueType)
            {
                throw new WeaverException(
                    $"reference contract '{contract.DeclaredType}' resolves to " +
                    $"'{declared.ClosedType.FullName}', " +
                    "which is neither a class nor an interface.");
            }

            foreach (ManifestReferenceImplementer listed in contract.Implementers)
            {
                ResolvedManifestType implementation = implementations[listed.FullName];
                if (!IsIlAssignableTo(implementation.ClosedType, declared.ClosedType))
                {
                    throw new WeaverException(
                        $"reference contract '{contract.DeclaredType}' lists implementation " +
                        $"'{listed.FullName}', but the shipped IL type is not assignable to the " +
                        "declared contract.");
                }
            }
        }
    }

    private static void ValidateReferenceImplementationShape(
        ResolvedManifestType implementation,
        string manifestFullName)
    {
        TypeDefinition definition = implementation.Definition;
        if (!definition.IsClass || definition.IsValueType || definition.IsInterface)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' must be a class in shipped IL.");
        }
        if (definition.IsAbstract)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' must be concrete in shipped IL.");
        }
        if (ContainsOpenCecilType(implementation.ClosedType))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' contains open or unbound generic arguments in shipped IL.");
        }
        if (!definition.IsSerializable)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' is not [Serializable] in shipped IL.");
        }
        if (!IsFactoryAccessibleType(definition))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' is not accessible to its generated factory.");
        }
        bool hasFactoryConstructor = definition.Methods.Any(method =>
            method.IsConstructor &&
            !method.IsStatic &&
            method.Parameters.Count == 0 &&
            (method.IsPublic || method.IsAssembly || method.IsFamilyOrAssembly));
        if (!hasFactoryConstructor)
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' has no parameterless constructor " +
                "accessible to its generated factory.");
        }
        if (DerivesFromFullName(definition, ComponentFullName) ||
            DerivesFromFullName(definition, AcaciaScriptFullName))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' cannot derive from Component or AcaciaScript.");
        }
        if (ImplementsInterfaceFullName(definition, AcaciaReferenceObjectFullName))
        {
            throw new WeaverException(
                $"reference implementation '{manifestFullName}' already implements " +
                $"{AcaciaReferenceObjectFullName}; that runtime attachment contract is Weaver-owned " +
                "and cannot be authored by game code.");
        }
    }

}
