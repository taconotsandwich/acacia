using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static string GetComponentSchemaFieldTypeJson(SerializableFieldInfo field)
        {
            switch (field.Category)
            {
                case "float":
                case "double":
                    return "\"Float\"";
                case "int":
                case "long":
                case "short":
                case "ushort":
                case "uint":
                case "sbyte":
                    return "\"Int\"";
                case "bool":
                    return "\"Bool\"";
                case "byte":
                    return "\"U8\"";
                case "ulong":
                    return "\"U64\"";
                case "string":
                    return "\"String\"";
                case "Vector2":
                    return "\"Vec2\"";
                case "Vector3":
                    return "\"Vec3\"";
                case "Vector4":
                    return "\"Vec4\"";
                case "Quaternion":
                    return "\"Quat\"";
                case "Color":
                case "Color32":
                    return "\"Color\"";
                case "enum":
                    return "{\"Enum\":" + JsonStringArray(field.EnumVariants) + "}";
                case "data":
                    return "{\"AssetRef\":\"AcaciaData\"}";
                case "assetRef":
                    return "{\"AssetRef\":" + JsonString(field.AssetTypeDisplayName ?? field.AssetTypeName ?? "Asset") + "}";
                case "assetRefBare":
                    return "{\"AssetRef\":" + JsonString(GetSimpleName(field.TypeName)) + "}";
                case "nodeRef":
                    return "\"EntityRef\"";
                case "componentRef":
                    return "{\"ComponentRef\":" + DescriptorRefJson(
                        field.ComponentTypeDescriptorKey
                            ?? throw new InvalidOperationException(
                                "Component reference is missing its descriptor key: " + field.TypeName)) + "}";
                default:
                    return "\"String\"";
            }
        }

        private static string GetDescriptorFieldTypeJson(SerializableFieldInfo field)
        {
            switch (field.Category)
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
                    return "{\"kind\":\"string\"}";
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
                case "enum":
                    return "{\"kind\":\"enum\",\"variants\":" + JsonStringArray(field.EnumVariants) + "}";
                case "array":
                case "list":
                case "hashSet":
                    return "{\"kind\":\"array\",\"element\":" + GetDescriptorElementTypeJson(
                        field.ElementCategory,
                        field.ElementTypeName,
                        field.ElementComponentTypeDescriptorKey,
                        field.ElementEnumVariants,
                        field.ElementSubFields,
                        field.ReferenceContract) + "}";
                case "dictionary":
                    return GetDescriptorDictionaryTypeJson(field);
                case "serializable":
                    return "{\"kind\":\"table\",\"fields\":" + BuildNestedDescriptorFieldsJson(field.SubFields) + "}";
                case "data":
                    {
                        string dataKey = GetSimpleName(field.TypeName);
                        if (!string.IsNullOrEmpty(dataKey))
                            return "{\"kind\":\"assetRef\",\"asset_type\":{\"id\":" +
                                JsonString(DescriptorIdForKey(dataKey)) + ",\"key\":" + JsonString(dataKey) + "}}";
                        return "{\"kind\":\"assetRef\",\"asset_type\":null}";
                    }
                case "assetRef":
                    {
                        string key = field.AssetTypeDisplayName ?? string.Empty;
                        if (key.Length > 0)
                            return "{\"kind\":\"assetRef\",\"asset_type\":{\"id\":" +
                                JsonString(DescriptorIdForKey(key)) + ",\"key\":" + JsonString(key) + "}}";
                        return "{\"kind\":\"assetRef\",\"asset_type\":null}";
                    }
                case "assetRefBare":
                    {
                        string bareKey = GetSimpleName(field.TypeName);
                        if (!string.IsNullOrEmpty(bareKey))
                            return "{\"kind\":\"assetRef\",\"asset_type\":{\"id\":" +
                                JsonString(DescriptorIdForKey(bareKey)) + ",\"key\":" + JsonString(bareKey) + "}}";
                        return "{\"kind\":\"assetRef\",\"asset_type\":null}";
                    }
                case "nodeRef":
                    return "{\"kind\":\"entityRef\"}";
                case "componentRef":
                    return "{\"kind\":\"componentRef\",\"component_type\":" + DescriptorRefJson(
                        field.ComponentTypeDescriptorKey
                            ?? throw new InvalidOperationException(
                                "Component reference is missing its descriptor key: " + field.TypeName)) + "}";
                case "reference":
                    return GetDescriptorReferenceTypeJson(field.ReferenceContract);
                default:
                    return "{\"kind\":\"string\"}";
            }
        }

        private static string GetDescriptorElementTypeJson(
            string? category,
            string? typeName,
            string? componentTypeDescriptorKey,
            IReadOnlyList<string>? enumVariants = null,
            List<SerializableFieldInfo>? subFields = null,
            ReferenceContractInfo? referenceContract = null)
        {
            SerializableFieldInfo pseudo = new SerializableFieldInfo(
                "element",
                typeName ?? "string",
                category ?? "string",
                enumVariants: enumVariants?.ToList(),
                subFields: subFields,
                componentTypeDescriptorKey: componentTypeDescriptorKey,
                referenceContract: referenceContract);
            return GetDescriptorFieldTypeJson(pseudo);
        }

        private static string GetDescriptorDictionaryTypeJson(SerializableFieldInfo field)
        {
            string visibility =
                "{\"serializable\":true,\"editorVisible\":true,\"scriptVisible\":true}";
            string keyType = GetDescriptorElementTypeJson(
                field.KeyCategory,
                field.KeyTypeName,
                componentTypeDescriptorKey: null,
                enumVariants: field.KeyEnumVariants,
                subFields: field.KeySubFields);
            string valueType = GetDescriptorElementTypeJson(
                field.ValueCategory,
                field.ValueTypeName,
                field.ValueComponentTypeDescriptorKey,
                field.ValueEnumVariants,
                field.ValueSubFields,
                field.ReferenceContract);
            return "{\"kind\":\"array\",\"element\":{\"kind\":\"table\",\"fields\":[" +
                "{\"name\":\"Key\",\"displayName\":\"Key\",\"ty\":" + keyType +
                ",\"visibility\":" + visibility + "}," +
                "{\"name\":\"Value\",\"displayName\":\"Value\",\"ty\":" + valueType +
                ",\"visibility\":" + visibility + "}]}}";
        }

        private static string GetDescriptorReferenceTypeJson(ReferenceContractInfo? contract)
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

        private static void AppendSchemaAttributesJson(StringBuilder sb, List<FieldAttributeData> attributes)
        {
            sb.Append('[');
            for (int i = 0; i < attributes.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                FieldAttributeData attribute = attributes[i];
                sb.Append('{');
                AppendJsonProperty(sb, "kind", SchemaAttributeKind(attribute.Kind));
                foreach (var kvp in attribute.Params)
                {
                    sb.Append(',');
                    AppendJsonPropertyName(sb, SchemaAttributeParameterName(kvp.Key));
                    sb.Append(CSharpLiteralToJson(kvp.Value));
                }
                sb.Append('}');
            }
            sb.Append(']');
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
                if (attribute.Params.Count == 0)
                {
                    sb.Append("null");
                }
                else
                {
                    sb.Append('{');
                    bool first = true;
                    foreach (var kvp in attribute.Params)
                    {
                        if (!first)
                            sb.Append(',');
                        AppendJsonPropertyName(sb, DescriptorAttributeParameterName(kvp.Key));
                        sb.Append(CSharpLiteralToJson(kvp.Value));
                        first = false;
                    }
                    sb.Append('}');
                }
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static void AppendRequiredDescriptorRefsJson(StringBuilder sb, List<string> requiredComponentNames)
        {
            sb.Append('[');
            for (int i = 0; i < requiredComponentNames.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');

                string key = DefaultDescriptorKeyForComponent(requiredComponentNames[i]);
                sb.Append('{');
                AppendJsonProperty(sb, "id", DescriptorIdForKey(key));
                sb.Append(',');
                AppendJsonProperty(sb, "key", key);
                sb.Append('}');
            }
            sb.Append(']');
        }

        private static string DescriptorRefJson(string key)
        {
            return "{\"id\":" + JsonString(DescriptorIdForKey(key)) +
                ",\"key\":" + JsonString(key) + "}";
        }

        private static void AppendStringArrayJson(StringBuilder sb, IReadOnlyList<string> values)
        {
            sb.Append('[');
            for (int i = 0; i < values.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');
                sb.Append(JsonString(values[i]));
            }
            sb.Append(']');
        }

        private static string ScriptDescriptorKey(string fullyQualifiedName)
        {
            return "script://GameAssembly/" + fullyQualifiedName;
        }

        private static string DefaultDescriptorKeyForComponent(string name)
        {
            switch (name)
            {
                case "Transform3D":
                    return "acacia.core.Transform3D";
                case "Transform2D":
                    return "acacia.core.Transform2D";
                case "Camera3D":
                    return "acacia.render3d.Camera3D";
                case "MeshFilter3D":
                    return "acacia.render3d.MeshFilter3D";
                case "MeshRenderer3D":
                    return "acacia.render3d.MeshRenderer3D";
                case "SkinnedMeshRenderer3D":
                    return "acacia.render3d.SkinnedMeshRenderer3D";
                case "BillboardRenderer3D":
                    return "acacia.render3d.BillboardRenderer3D";
                case "Decal3D":
                    return "acacia.render3d.Decal3D";
                case "ParticleSystem3D":
                case "ParticleSystemRenderer3D":
                    return "acacia.particles3d.ParticleSystem3D";
                case "ParticleSystem2D":
                    return "acacia.particles2d.ParticleSystem2D";
                case "DirectionalLight3D":
                    return "acacia.render3d.DirectionalLight3D";
                case "PointLight3D":
                    return "acacia.render3d.PointLight3D";
                case "SpotLight3D":
                    return "acacia.render3d.SpotLight3D";
                case "LineRenderer3D":
                    return "acacia.render3d.LineRenderer3D";
                case "TrailRenderer3D":
                    return "acacia.render3d.TrailRenderer3D";
                case "Animator3D":
                    return "acacia.animation.Animator3D";
                case "Camera2D":
                    return "acacia.render2d.Camera2D";
                case "SpriteRenderer2D":
                    return "acacia.render2d.SpriteRenderer2D";
                case "Animator2D":
                    return "acacia.animation.Animator2D";
                case "Cloth3D":
                    return "acacia.cloth.Cloth3D";
                case "BoxCollider3D":
                case "SphereCollider3D":
                case "CapsuleCollider3D":
                case "CylinderCollider3D":
                case "ConeCollider3D":
                case "MeshCollider3D":
                case "HeightfieldCollider3D":
                case "Collider3D":
                    return "acacia.physics3d.Collider3D";
                case "Rigidbody3D":
                    return "acacia.physics3d.Rigidbody3D";
                case "CharacterController3D":
                    return "acacia.physics3d.CharacterController3D";
                case "Rigidbody2D":
                    return "acacia.physics2d.Rigidbody2D";
                case "CircleCollider2D":
                case "BoxCollider2D":
                case "CapsuleCollider2D":
                case "PolygonCollider2D":
                case "EdgeCollider2D":
                case "Collider2D":
                    return "acacia.physics2d.Collider2D";
                case "CharacterController2D":
                    return "acacia.physics2d.CharacterController2D";
                case "Layers2D":
                    return "acacia.physics2d.Layers2D";
                case "PointLight2D":
                    return "acacia.render2d.PointLight2D";
                case "DirectionalLight2D":
                    return "acacia.render2d.DirectionalLight2D";
                case "AmbientLight2D":
                    return "acacia.render2d.AmbientLight2D";
                case "ShadowCaster2D":
                    return "acacia.render2d.ShadowCaster2D";
                case "AudioSource3D":
                    return "acacia.audio.AudioSource3D";
                case "AudioListener3D":
                    return "acacia.audio.AudioListener3D";
                case "AudioSource2D":
                    return "acacia.audio.AudioSource2D";
                case "AudioListener2D":
                    return "acacia.audio.AudioListener2D";
                case "UICanvas":
                    return "acacia.ui.Canvas";
                case "NavMeshAgent3D":
                    return "acacia.navigation3d.NavMeshAgent";
                case "NavMeshSurface3D":
                    return "acacia.navigation3d.NavMeshSurface";
                case "NavMeshObstacle3D":
                    return "acacia.navigation3d.NavMeshObstacle";
                default:
                    if (name.Contains("://") || name.StartsWith("acacia.", StringComparison.Ordinal))
                        return name;
                    return "acacia.component." + name;
            }
        }

    }
}
