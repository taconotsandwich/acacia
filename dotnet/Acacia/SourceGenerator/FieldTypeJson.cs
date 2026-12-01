using System;
using Acacia.Shared;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// <c>acacia_api_desc::FieldType</c> JSON (<c>{"kind":...}</c>) shared by the
    /// behaviour descriptor manifest and the data-asset schema manifest.
    /// </summary>
    internal static class FieldTypeJson
    {
        internal const string StringType = "{\"kind\":\"string\"}";

        /// <summary>
        /// A nested table whose own fields are described elsewhere; the data-asset
        /// inspector renders it from the nested type's populate helper.
        /// </summary>
        internal const string TableType = "{\"kind\":\"table\"}";

        /// <summary>An array of <see cref="TableType"/> (TOML <c>[[array-of-tables]]</c>).</summary>
        internal const string TableArrayType = "{\"kind\":\"array\",\"element\":" + TableType + "}";

        /// <summary>An <c>assetRef</c> with no known asset type.</summary>
        internal const string UntypedAssetRef = "{\"kind\":\"assetRef\",\"asset_type\":null}";

        /// <summary>
        /// The field type of a scalar, string, vector or color serialization category
        /// (<c>float</c>, <c>int</c>, <c>Vector3</c>, <c>Color32</c>, ...), or null when
        /// <paramref name="category"/> is not one.
        /// </summary>
        internal static string? ForScalar(string? category)
        {
            switch (category)
            {
                case "float":
                    return "{\"kind\":\"f32\"}";
                case "double":
                    return "{\"kind\":\"f64\"}";
                case "int":
                case "short":
                case "sbyte":
                    return "{\"kind\":\"i32\"}";
                case "long":
                    return "{\"kind\":\"i64\"}";
                case "uint":
                case "ushort":
                case "byte":
                    return "{\"kind\":\"u32\"}";
                case "ulong":
                    return "{\"kind\":\"u64\"}";
                case "bool":
                    return "{\"kind\":\"bool\"}";
                case "string":
                    return StringType;
                case "Vector2":
                    return "{\"kind\":\"vec2\"}";
                case "Vector3":
                    return "{\"kind\":\"vec3\"}";
                case "Vector4":
                    return "{\"kind\":\"vec4\"}";
                case "Quaternion":
                    return "{\"kind\":\"quat\"}";
                case "Color":
                case "Color32":
                    return "{\"kind\":\"color\"}";
                default:
                    return null;
            }
        }

        internal static string ForEnum(string variantsJson) =>
            "{\"kind\":\"enum\",\"variants\":" + variantsJson + "}";

        internal static string ForEnum(string variantsJson, string valuesJson) =>
            "{\"kind\":\"enum\",\"variants\":" + variantsJson + ",\"values\":" + valuesJson + "}";

        internal static string ForArray(string elementJson) =>
            "{\"kind\":\"array\",\"element\":" + elementJson + "}";

        internal static string ForTable(string fieldsJson) =>
            "{\"kind\":\"table\",\"fields\":" + fieldsJson + "}";

        /// <summary>
        /// The typed <c>assetRef</c> field type for an asset catalog key. The
        /// <c>asset_type</c> DescriptorRef carries the key and its UUIDv5 id (both
        /// required by the Rust deserializer), quoted by <paramref name="jsonString"/>.
        /// The key stays snake_case <c>asset_type</c>: serde's
        /// <c>rename_all = "camelCase"</c> on FieldType renames variant tags only, and a
        /// camelCase key would be silently ignored.
        /// </summary>
        internal static string ForAssetRef(string key, Func<string, string> jsonString) =>
            "{\"kind\":\"assetRef\",\"asset_type\":{\"id\":" +
                jsonString(DescriptorIdContract.DescriptorId(key)) + ",\"key\":" + jsonString(key) + "}}";
    }
}
