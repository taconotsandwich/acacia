using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using Acacia.Shared;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static string GetDescriptorFieldTypeJson(SerializableFieldInfo field)
        {
            string? scalar = FieldTypeJson.ForScalar(field.Category);
            if (scalar != null)
                return scalar;

            switch (field.Category)
            {
                case "enum":
                    return FieldTypeJson.ForEnum(
                        GeneratorStrings.JsonStringArray(field.EnumVariants.Select(member => member.Name)),
                        "[" + string.Join(",", field.EnumVariants.Select(member => member.ValueJson)) + "]"
                    );
                case "array":
                case "list":
                case "hashSet":
                    return FieldTypeJson.ForArray(
                        GetDescriptorElementTypeJson(
                            field.ElementCategory,
                            field.ElementTypeName,
                            field.ElementComponentTypeDescriptorKey,
                            field.ElementEnumVariants,
                            field.ElementSubFields,
                            field.ReferenceContract
                        )
                    );
                case "dictionary":
                    return GetDescriptorDictionaryTypeJson(field);
                case "serializable":
                    return FieldTypeJson.ForTable(BuildNestedDescriptorFieldsJson(field.SubFields));
                case "data":
                case "assetRefBare":
                {
                    string key = GeneratorNaming.SimpleName(field.TypeName);
                    return key.Length > 0
                        ? FieldTypeJson.ForAssetRef(key, GeneratorStrings.JsonString)
                        : FieldTypeJson.UntypedAssetRef;
                }
                case "assetRef":
                {
                    string key = field.AssetTypeDisplayName ?? string.Empty;
                    return key.Length > 0
                        ? FieldTypeJson.ForAssetRef(key, GeneratorStrings.JsonString)
                        : FieldTypeJson.UntypedAssetRef;
                }
                case "nodeRef":
                    return "{\"kind\":\"entityRef\"}";
                case "componentRef":
                    return "{\"kind\":\"componentRef\",\"component_type\":"
                        + DescriptorRefJson(
                            field.ComponentTypeDescriptorKey
                                ?? throw new InvalidOperationException(
                                    "Component reference is missing its descriptor key: " + field.TypeName
                                )
                        )
                        + "}";
                case "reference":
                    return GetDescriptorReferenceTypeJson(field.ReferenceContract);
                default:
                    return FieldTypeJson.StringType;
            }
        }

        private static string GetDescriptorElementTypeJson(
            string? category,
            string? typeName,
            string? componentTypeDescriptorKey,
            IReadOnlyList<EnumMemberInfo>? enumVariants = null,
            List<SerializableFieldInfo>? subFields = null,
            ReferenceContractInfo? referenceContract = null
        )
        {
            SerializableFieldInfo pseudo = new SerializableFieldInfo(
                "element",
                typeName ?? "string",
                category ?? "string",
                enumVariants: enumVariants?.ToList(),
                subFields: subFields,
                componentTypeDescriptorKey: componentTypeDescriptorKey,
                referenceContract: referenceContract
            );
            return GetDescriptorFieldTypeJson(pseudo);
        }

        private static string GetDescriptorDictionaryTypeJson(SerializableFieldInfo field)
        {
            string visibility = "{\"serializable\":true,\"editorVisible\":true,\"scriptVisible\":true}";
            string keyType = GetDescriptorElementTypeJson(
                field.KeyCategory,
                field.KeyTypeName,
                componentTypeDescriptorKey: null,
                enumVariants: field.KeyEnumVariants,
                subFields: field.KeySubFields
            );
            string valueType = GetDescriptorElementTypeJson(
                field.ValueCategory,
                field.ValueTypeName,
                field.ValueComponentTypeDescriptorKey,
                field.ValueEnumVariants,
                field.ValueSubFields,
                field.ReferenceContract
            );
            return FieldTypeJson.ForArray(
                FieldTypeJson.ForTable(
                    "["
                        + "{\"name\":\"Key\",\"displayName\":\"Key\",\"ty\":"
                        + keyType
                        + ",\"visibility\":"
                        + visibility
                        + "},"
                        + "{\"name\":\"Value\",\"displayName\":\"Value\",\"ty\":"
                        + valueType
                        + ",\"visibility\":"
                        + visibility
                        + "}]"
                )
            );
        }

        internal static string GetDescriptorReferenceTypeJson(ReferenceContractInfo? contract)
        {
            if (contract == null)
                throw new InvalidOperationException("Reference descriptor is missing its contract");

            var sb = new StringBuilder();
            sb.Append("{\"kind\":\"reference\",\"contract\":{");
            AppendJsonProperty(sb, "declared_type", contract.DeclaredType);
            sb.Append(",\"implementers\":[");
            for (int i = 0; i < contract.Implementers.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');
                ReferenceImplementerInfo implementer = contract.Implementers[i];
                sb.Append('{');
                AppendJsonProperty(sb, "full_name", implementer.FullyQualifiedName);
                sb.Append(",\"type_id\":");
                sb.Append(implementer.TypeId.ToString(CultureInfo.InvariantCulture));
                sb.Append('}');
            }
            sb.Append("]}}");
            return sb.ToString();
        }

        private static string BuildNestedDescriptorFieldsJson(List<SerializableFieldInfo>? fields)
        {
            if (fields == null)
                return "[]";

            StringBuilder sb = new StringBuilder();
            AppendDescriptorFieldsJson(sb, fields);
            return sb.ToString();
        }

        private static string GetDefaultValueJson(SerializableFieldInfo field)
        {
            switch (field.Category)
            {
                case "float":
                case "double":
                    return "0.0";
                case "int":
                case "long":
                case "short":
                case "ushort":
                case "uint":
                case "ulong":
                case "byte":
                case "sbyte":
                    return "0";
                case "bool":
                    return "false";
                case "string":
                case "array":
                case "list":
                case "dictionary":
                case "data":
                case "assetRefBare":
                case "nodeRef":
                case "componentRef":
                case "serializable":
                    return "null";
                case "char":
                    return "0";
                case "Vector2":
                    return "[0.0,0.0]";
                case "Vector3":
                    return "[0.0,0.0,0.0]";
                case "Vector4":
                case "Color":
                case "Color32":
                case "Quaternion":
                    return "[0.0,0.0,0.0,0.0]";
                default:
                    return "null";
            }
        }

        private static void AppendDescriptorAttributesJson(StringBuilder sb, List<FieldAttributeData> attributes)
        {
            sb.Append('[');
            for (int i = 0; i < attributes.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                FieldAttributeData attribute = attributes[i];
                sb.Append('{');
                AppendJsonProperty(sb, "name", attribute.Kind);
                sb.Append(",\"arguments\":");
                if (attribute.JsonParams.Count == 0)
                {
                    sb.Append("null");
                }
                else
                {
                    sb.Append('{');
                    bool first = true;
                    foreach (var kvp in attribute.JsonParams)
                    {
                        if (!first)
                            sb.Append(',');
                        AppendJsonPropertyName(sb, DescriptorAttributeParameterName(kvp.Key));
                        sb.Append(kvp.Value);
                        first = false;
                    }
                    sb.Append('}');
                }
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static void AppendRequiredDescriptorRefsJson(
            StringBuilder sb,
            List<RequiredComponentInfo> requiredComponents
        )
        {
            sb.Append('[');
            for (int i = 0; i < requiredComponents.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                string key = requiredComponents[i].DescriptorKey;
                sb.Append('{');
                AppendJsonProperty(sb, "id", DescriptorIdContract.DescriptorId(key));
                sb.Append(',');
                AppendJsonProperty(sb, "key", key);
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static string DescriptorRefJson(string key)
        {
            return "{\"id\":"
                + GeneratorStrings.JsonString(DescriptorIdContract.DescriptorId(key))
                + ",\"key\":"
                + GeneratorStrings.JsonString(key)
                + "}";
        }

        private static void AppendStringArrayJson(StringBuilder sb, IReadOnlyList<string> values)
        {
            sb.Append('[');
            for (int i = 0; i < values.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');
                sb.Append(GeneratorStrings.JsonString(values[i]));
            }
            sb.Append(']');
        }

        private static string ScriptDescriptorKey(string fullyQualifiedName)
        {
            return "script://GameAssembly/" + fullyQualifiedName;
        }
    }
}
