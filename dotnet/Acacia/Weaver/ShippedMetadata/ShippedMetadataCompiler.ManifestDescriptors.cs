using System.Text;
using System.Text.Json;
using Acacia.Shared;

namespace Acacia.Weaver.ShippedMetadata;

public static partial class ShippedMetadataCompiler
{
    private static void ValidateDescriptorClassification(JsonElement component, string ownerName)
    {
        if (
            !component.TryGetProperty("classification", out JsonElement classification)
            || classification.ValueKind != JsonValueKind.Object
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' omits classification.");
        }
        RequireExactProperties(
            classification,
            ["authoring", "runtimeOnly", "hidden", "serializable", "scriptVisible"],
            "descriptor classification"
        );
        // A script is offered for authoring, or [HideInAddComponentMenu]
        // leaves it out of the picker; either way it serializes and stays
        // visible to scripts.
        bool hidden = HasBooleanValue(classification, "hidden", true);
        if (
            !HasBooleanValue(classification, "authoring", !hidden)
            || !HasBooleanValue(classification, "runtimeOnly", false)
            || !HasBooleanValue(classification, "hidden", hidden)
            || !HasBooleanValue(classification, "serializable", true)
            || !HasBooleanValue(classification, "scriptVisible", true)
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has invalid classification.");
        }
    }

    /// <summary>
    /// Checks where a script's descriptor places it in the Add Component
    /// menu: the Scripting category or a nonempty custom one (an
    /// [AddComponentMenu] group), and an integer menu order when one is
    /// present.
    /// </summary>
    private static void ValidateDescriptorPlacement(JsonElement component, string ownerName)
    {
        JsonElement category = component.GetProperty("category");
        bool scripting = category.ValueKind == JsonValueKind.String && category.GetString() == "scripting";
        bool custom =
            category.ValueKind == JsonValueKind.Object
            && category.EnumerateObject().Count() == 1
            && category.TryGetProperty("custom", out JsonElement group)
            && group.ValueKind == JsonValueKind.String
            && !string.IsNullOrWhiteSpace(group.GetString());
        bool ordered =
            !component.TryGetProperty("menuOrder", out JsonElement order)
            || (order.ValueKind == JsonValueKind.Number && order.TryGetInt32(out _));
        if (!(scripting || custom) || !ordered)
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has an invalid menu placement.");
        }
    }

    /// <summary>
    /// Checks a script descriptor's [HelpUrl] page and [Icon] path: each, when
    /// present, a nonblank string. The generator has already checked their
    /// shape, and the editor checks it again when it loads the descriptor.
    /// </summary>
    private static void ValidateDescriptorHelpAndIcon(JsonElement component, string ownerName)
    {
        foreach (string property in new[] { "helpUrl", "icon" })
        {
            if (
                component.TryGetProperty(property, out JsonElement value)
                && (value.ValueKind != JsonValueKind.String || string.IsNullOrWhiteSpace(value.GetString()))
            )
            {
                throw new WeaverException($"descriptor script owner '{ownerName}' has an invalid {property}.");
            }
        }
    }

    /// <summary>
    /// Checks a script descriptor's [SelectionBase] flag: a boolean when
    /// present.
    /// </summary>
    private static void ValidateDescriptorSelectionBase(JsonElement component, string ownerName)
    {
        if (
            component.TryGetProperty("selectionBase", out JsonElement selectionBase)
            && selectionBase.ValueKind is not (JsonValueKind.True or JsonValueKind.False)
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has an invalid selectionBase.");
        }
    }

    private static void ValidateDescriptorRequirements(JsonElement component, string ownerName)
    {
        if (
            !component.TryGetProperty("required", out JsonElement required)
            || required.ValueKind != JsonValueKind.Array
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' omits required refs.");
        }
        var keys = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonElement reference in required.EnumerateArray())
        {
            if (reference.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"descriptor script owner '{ownerName}' has invalid required ref.");
            RequireExactProperties(reference, ["id", "key"], "descriptor required ref");
            JsonElement keyElement = reference.GetProperty("key");
            JsonElement idElement = reference.GetProperty("id");
            string key =
                keyElement.ValueKind == JsonValueKind.String ? keyElement.GetString() ?? string.Empty : string.Empty;
            string id =
                idElement.ValueKind == JsonValueKind.String ? idElement.GetString() ?? string.Empty : string.Empty;
            if (
                key.Length == 0
                || !keys.Add(key)
                || !string.Equals(id, DescriptorIdContract.DescriptorId(key), StringComparison.Ordinal)
            )
            {
                throw new WeaverException($"descriptor script owner '{ownerName}' has noncanonical required ref.");
            }
        }
    }

    private static void ValidateDescriptorFieldShape(JsonElement field, string ownerName)
    {
        string[] required = ["name", "displayName", "ty", "attributes", "visibility"];
        string[] names = field.EnumerateObject().Select(property => property.Name).ToArray();
        if (
            names.Except([.. required, "defaultValue", "formerNames"], StringComparer.Ordinal).Any()
            || required.Any(name => !field.TryGetProperty(name, out _))
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed field schema.");
        }
        if (
            field.GetProperty("displayName").ValueKind != JsonValueKind.String
            || field.GetProperty("ty").ValueKind != JsonValueKind.Object
            || field.GetProperty("attributes").ValueKind != JsonValueKind.Array
            || field.GetProperty("visibility").ValueKind != JsonValueKind.Object
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed field values.");
        }
        if (string.IsNullOrWhiteSpace(field.GetProperty("displayName").GetString()))
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has an empty field display name.");
        }
        ValidateDescriptorFieldType(field.GetProperty("ty"), ownerName);
        ValidateDescriptorAttributes(field.GetProperty("attributes"), ownerName);
        ValidateFormerNames(field, ownerName);
        JsonElement visibility = field.GetProperty("visibility");
        RequireExactProperties(
            visibility,
            ["serializable", "editorVisible", "scriptVisible"],
            "descriptor field visibility"
        );
        if (
            !HasBooleanValue(visibility, "serializable", true)
            || !HasBooleanValue(visibility, "scriptVisible", true)
            || visibility.GetProperty("editorVisible").ValueKind is not (JsonValueKind.True or JsonValueKind.False)
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has invalid field visibility.");
        }
    }

    private static void ValidateDescriptorFieldType(JsonElement type, string ownerName)
    {
        if (
            type.ValueKind != JsonValueKind.Object
            || !type.TryGetProperty("kind", out JsonElement kindElement)
            || kindElement.ValueKind != JsonValueKind.String
            || string.IsNullOrWhiteSpace(kindElement.GetString())
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has a malformed field type.");
        }

        string kind = kindElement.GetString()!;
        switch (kind)
        {
            case "f32":
            case "f64":
            case "i8":
            case "i16":
            case "i32":
            case "i64":
            case "u8":
            case "u16":
            case "u32":
            case "u64":
            case "bool":
            case "string":
            case "vec2":
            case "vec3":
            case "vec4":
            case "quat":
            case "color":
            case "entityRef":
                RequireExactProperties(type, ["kind"], "descriptor field type");
                return;
            case "enum":
                RequireExactProperties(type, ["kind", "variants", "values"], "descriptor enum field type");
                if (
                    type.GetProperty("variants").ValueKind != JsonValueKind.Array
                    || type.GetProperty("variants")
                        .EnumerateArray()
                        .Any(variant =>
                            variant.ValueKind != JsonValueKind.String || string.IsNullOrWhiteSpace(variant.GetString())
                        )
                    || type.GetProperty("values").ValueKind != JsonValueKind.Array
                    || type.GetProperty("values").GetArrayLength() != type.GetProperty("variants").GetArrayLength()
                    || type.GetProperty("values")
                        .EnumerateArray()
                        .Any(value => value.ValueKind is not (JsonValueKind.Number or JsonValueKind.String))
                )
                {
                    throw new WeaverException($"descriptor script owner '{ownerName}' has malformed enum variants.");
                }
                return;
            case "array":
                RequireExactProperties(type, ["kind", "element"], "descriptor array field type");
                ValidateDescriptorFieldType(type.GetProperty("element"), ownerName);
                return;
            case "table":
                RequireExactProperties(type, ["kind", "fields"], "descriptor table field type");
                ValidateDescriptorNestedFields(type.GetProperty("fields"), ownerName);
                return;
            case "assetRef":
                RequireExactProperties(type, ["kind", "asset_type"], "descriptor asset-ref field type");
                ValidateDescriptorRef(type.GetProperty("asset_type"), ownerName, allowNull: true);
                return;
            case "componentRef":
                RequireExactProperties(type, ["kind", "component_type"], "descriptor component-ref field type");
                ValidateDescriptorRef(type.GetProperty("component_type"), ownerName, allowNull: false);
                return;
            case "reference":
                RequireExactProperties(type, ["kind", "contract"], "descriptor reference field type");
                ValidateDescriptorReferenceContract(type.GetProperty("contract"), ownerName);
                return;
            default:
                throw new WeaverException($"descriptor script owner '{ownerName}' uses unknown field type '{kind}'.");
        }
    }

    private static void ValidateDescriptorNestedFields(JsonElement fields, string ownerName)
    {
        if (fields.ValueKind != JsonValueKind.Array)
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed nested fields.");
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (JsonElement field in fields.EnumerateArray())
        {
            if (field.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"descriptor script owner '{ownerName}' has a non-object nested field.");
            string[] required = ["name", "displayName", "ty", "visibility"];
            string[] allowed = [.. required, "attributes", "defaultValue", "formerNames"];
            string[] actual = field.EnumerateObject().Select(property => property.Name).ToArray();
            if (
                actual.Except(allowed, StringComparer.Ordinal).Any()
                || required.Any(name => !field.TryGetProperty(name, out _))
            )
            {
                throw new WeaverException($"descriptor script owner '{ownerName}' has malformed nested field schema.");
            }
            JsonElement nameElement = field.GetProperty("name");
            JsonElement displayName = field.GetProperty("displayName");
            string name =
                nameElement.ValueKind == JsonValueKind.String ? nameElement.GetString() ?? string.Empty : string.Empty;
            if (
                string.IsNullOrWhiteSpace(name)
                || !names.Add(name)
                || displayName.ValueKind != JsonValueKind.String
                || string.IsNullOrWhiteSpace(displayName.GetString())
            )
            {
                throw new WeaverException($"descriptor script owner '{ownerName}' has invalid nested field identity.");
            }
            ValidateDescriptorFieldType(field.GetProperty("ty"), ownerName);
            if (field.TryGetProperty("attributes", out JsonElement attributes))
                ValidateDescriptorAttributes(attributes, ownerName);
            ValidateFormerNames(field, ownerName);
            ValidateDescriptorVisibility(field.GetProperty("visibility"), ownerName);
        }
    }

    private static void ValidateFormerNames(JsonElement value, string ownerName)
    {
        if (!value.TryGetProperty("formerNames", out JsonElement formerNames))
            return;
        if (
            formerNames.ValueKind != JsonValueKind.Array
            || formerNames.GetArrayLength() == 0
            || formerNames
                .EnumerateArray()
                .Any(name => name.ValueKind != JsonValueKind.String || string.IsNullOrEmpty(name.GetString()))
        )
        {
            throw new WeaverException($"script owner '{ownerName}' has malformed former names.");
        }
    }

    private static void ValidateDescriptorAttributes(JsonElement attributes, string ownerName)
    {
        if (attributes.ValueKind != JsonValueKind.Array)
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed attributes.");
        foreach (JsonElement attribute in attributes.EnumerateArray())
        {
            if (attribute.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"descriptor script owner '{ownerName}' has a non-object attribute.");
            RequireExactProperties(attribute, ["name", "arguments"], "descriptor field attribute");
            JsonElement name = attribute.GetProperty("name");
            JsonElement arguments = attribute.GetProperty("arguments");
            if (
                name.ValueKind != JsonValueKind.String
                || string.IsNullOrWhiteSpace(name.GetString())
                || arguments.ValueKind is not (JsonValueKind.Null or JsonValueKind.Object)
            )
            {
                throw new WeaverException($"descriptor script owner '{ownerName}' has a malformed field attribute.");
            }
        }
    }

    private static void ValidateDescriptorVisibility(JsonElement visibility, string ownerName)
    {
        if (visibility.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed visibility.");
        RequireExactProperties(
            visibility,
            ["serializable", "editorVisible", "scriptVisible"],
            "descriptor field visibility"
        );
        if (
            !HasBooleanValue(visibility, "serializable", true)
            || !HasBooleanValue(visibility, "scriptVisible", true)
            || visibility.GetProperty("editorVisible").ValueKind is not (JsonValueKind.True or JsonValueKind.False)
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has invalid field visibility.");
        }
    }

    private static void ValidateDescriptorRef(JsonElement reference, string ownerName, bool allowNull)
    {
        if (allowNull && reference.ValueKind == JsonValueKind.Null)
            return;
        if (reference.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed descriptor ref.");
        RequireExactProperties(reference, ["id", "key"], "descriptor field reference");
        JsonElement idElement = reference.GetProperty("id");
        JsonElement keyElement = reference.GetProperty("key");
        string id = idElement.ValueKind == JsonValueKind.String ? idElement.GetString() ?? string.Empty : string.Empty;
        string key =
            keyElement.ValueKind == JsonValueKind.String ? keyElement.GetString() ?? string.Empty : string.Empty;
        if (
            string.IsNullOrWhiteSpace(key)
            || !string.Equals(id, DescriptorIdContract.DescriptorId(key), StringComparison.Ordinal)
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has noncanonical descriptor ref.");
        }
    }

    private static void ValidateDescriptorReferenceContract(JsonElement contract, string ownerName)
    {
        if (contract.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed reference contract.");
        RequireExactProperties(contract, ["declared_type", "implementers"], "descriptor reference contract");
        JsonElement declaredType = contract.GetProperty("declared_type");
        JsonElement implementers = contract.GetProperty("implementers");
        if (
            declaredType.ValueKind != JsonValueKind.String
            || string.IsNullOrWhiteSpace(declaredType.GetString())
            || implementers.ValueKind != JsonValueKind.Array
        )
        {
            throw new WeaverException($"descriptor script owner '{ownerName}' has malformed reference contract.");
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        var ids = new HashSet<ulong>();
        foreach (JsonElement implementer in implementers.EnumerateArray())
        {
            if (implementer.ValueKind != JsonValueKind.Object)
                throw new WeaverException($"descriptor script owner '{ownerName}' has invalid implementer.");
            RequireExactProperties(implementer, ["full_name", "type_id"], "descriptor reference implementer");
            JsonElement fullNameElement = implementer.GetProperty("full_name");
            JsonElement typeIdElement = implementer.GetProperty("type_id");
            string fullName =
                fullNameElement.ValueKind == JsonValueKind.String
                    ? fullNameElement.GetString() ?? string.Empty
                    : string.Empty;
            if (
                string.IsNullOrWhiteSpace(fullName)
                || !typeIdElement.TryGetUInt64(out ulong typeId)
                || typeId == 0
                || typeId != XxHash64.Hash(Encoding.UTF8.GetBytes(fullName))
                || !names.Add(fullName)
                || !ids.Add(typeId)
            )
            {
                throw new WeaverException(
                    $"descriptor script owner '{ownerName}' has noncanonical reference implementer."
                );
            }
        }
    }

    private static bool HasBooleanValue(JsonElement value, string property, bool expected)
    {
        JsonElement element = value.GetProperty(property);
        return element.ValueKind is JsonValueKind.True or JsonValueKind.False && element.GetBoolean() == expected;
    }

    private static void RequireExactProperties(
        JsonElement value,
        IReadOnlyCollection<string> expected,
        string context
    ) => RequireProperties(value, expected, [], context);

    /// <summary>
    /// Requires every <paramref name="required"/> property once and allows
    /// the <paramref name="optional"/> ones; any other property is unknown.
    /// </summary>
    private static void RequireProperties(
        JsonElement value,
        IReadOnlyCollection<string> required,
        IReadOnlyCollection<string> optional,
        string context
    )
    {
        if (value.ValueKind != JsonValueKind.Object)
            throw new WeaverException($"{context} must be an object.");
        string[] actual = value.EnumerateObject().Select(property => property.Name).ToArray();
        if (
            actual.Distinct(StringComparer.Ordinal).Count() != actual.Length
            || required.Except(actual, StringComparer.Ordinal).Any()
            || actual.Except(required.Concat(optional), StringComparer.Ordinal).Any()
        )
        {
            throw new WeaverException($"{context} has missing or unknown properties.");
        }
    }
}
