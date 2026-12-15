// Custom value types of an input asset: a struct per value type and a
// ValueTypes class of their descriptors, both nested in the asset's controls struct.

using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class InputActionsGenerator
    {
        private static void EmitCustomValueStruct(StringBuilder sb, InputValueTypeInfo valueType)
        {
            string typeName = SanitizeIdentifier(valueType.Name);
            sb.AppendLine($"        public readonly struct {typeName}");
            sb.AppendLine("        {");

            if (valueType.Fields.Count > 0)
            {
                string parameters = string.Join(
                    ", ",
                    valueType.Fields.Select(f => FieldTypeToManagedType(f.Type) + " @" + ToParameterName(f.Name))
                );
                sb.AppendLine($"            public {typeName}({parameters})");
                sb.AppendLine("            {");
                foreach (InputValueFieldInfo field in valueType.Fields)
                {
                    sb.AppendLine(
                        $"                {SanitizeIdentifier(field.Name)} = @{ToParameterName(field.Name)};"
                    );
                }
                sb.AppendLine("            }");
                sb.AppendLine();
            }

            foreach (InputValueFieldInfo field in valueType.Fields)
            {
                sb.AppendLine(
                    $"            public {FieldTypeToManagedType(field.Type)} {SanitizeIdentifier(field.Name)} {{ get; "
                        + $"}}"
                );
            }

            sb.AppendLine("        }");
        }

        private static void EmitGeneratedValueTypes(StringBuilder sb, IReadOnlyList<InputValueTypeInfo> valueTypes)
        {
            sb.AppendLine("        public static class ValueTypes");
            sb.AppendLine("        {");
            foreach (InputValueTypeInfo valueType in valueTypes)
            {
                string typeName = SanitizeIdentifier(valueType.Name);
                string typeId = TypeIdLiteral(valueType.Name);
                string schemaHash = SchemaHashLiteral(valueType);
                int payloadSize = CustomValueSize(valueType);
                sb.AppendLine($"            public static InputValueType<{typeName}> {typeName} {{ get; }} =");
                sb.AppendLine(
                    $"                InputValueType<{typeName}>.Custom(\""
                        + $"{GeneratorStrings.LiteralBody(valueType.Name)}\", {typeId}, {schemaHash}, {payloadSize}, "
                        + $"TryRead{typeName.TrimStart('@')});"
                );
                sb.AppendLine();
            }

            foreach (InputValueTypeInfo valueType in valueTypes)
            {
                EmitCustomReader(sb, valueType);
                sb.AppendLine();
            }

            sb.AppendLine("            private static float ReadFloat32(ReadOnlySpan<byte> data, int offset) =>");
            sb.AppendLine(
                "                BitConverter.Int32BitsToSingle(BinaryPrimitives.ReadInt32LittleEndian(data."
                    + "Slice(offset, 4)));"
            );
            sb.AppendLine();
            sb.AppendLine("            private static int ReadInt32(ReadOnlySpan<byte> data, int offset) =>");
            sb.AppendLine("                BinaryPrimitives.ReadInt32LittleEndian(data.Slice(offset, 4));");

            sb.AppendLine("        }");
        }

        private static void EmitCustomReader(StringBuilder sb, InputValueTypeInfo valueType)
        {
            string typeName = SanitizeIdentifier(valueType.Name);
            string typeId = TypeIdLiteral(valueType.Name);
            string schemaHash = SchemaHashLiteral(valueType);
            int size = CustomValueSize(valueType);
            sb.AppendLine(
                $"            private static bool TryRead{typeName.TrimStart('@')}(InputValue value, out {typeName} "
                    + "result)"
            );
            sb.AppendLine("            {");
            if (size > 0)
            {
                sb.AppendLine(
                    $"                if (!value.TryGetCustom({typeId}, {schemaHash}, out ReadOnlyMemory<byte> memory) "
                        + $"|| memory.Length != {size})"
                );
            }
            else
            {
                sb.AppendLine(
                    $"                if (!value.TryGetCustom({typeId}, {schemaHash}, out ReadOnlyMemory<byte> memory))"
                );
            }
            sb.AppendLine("                {");
            sb.AppendLine("                    result = default;");
            sb.AppendLine("                    return false;");
            sb.AppendLine("                }");
            if (size > 0)
            {
                sb.AppendLine("                ReadOnlySpan<byte> data = memory.Span;");
            }

            int offset = 0;
            var argumentNames = new List<string>();
            foreach (InputValueFieldInfo field in valueType.Fields)
            {
                string variableName = "@" + ToParameterName(field.Name);
                argumentNames.Add(variableName);
                EmitFieldRead(sb, field.Type, variableName, offset);
                offset += FieldSize(field.Type);
            }

            if (argumentNames.Count > 0)
            {
                sb.AppendLine($"                result = new {typeName}({string.Join(", ", argumentNames)});");
            }
            else
            {
                sb.AppendLine($"                result = new {typeName}();");
            }
            sb.AppendLine("                return true;");
            sb.AppendLine("            }");
        }

        private static void EmitFieldRead(StringBuilder sb, string fieldType, string variableName, int offset)
        {
            switch (NormalizeFieldType(fieldType))
            {
                case "bool":
                    sb.AppendLine($"                bool {variableName} = data[{offset}] != 0;");
                    break;
                case "float":
                    sb.AppendLine($"                float {variableName} = ReadFloat32(data, {offset});");
                    break;
                case "int":
                    sb.AppendLine($"                int {variableName} = ReadInt32(data, {offset});");
                    break;
                case "Vector2":
                    sb.AppendLine(
                        $"                Vector2 {variableName} = new Vector2(ReadFloat32(data, {offset}), "
                            + $"ReadFloat32(data, {offset + 4}));"
                    );
                    break;
                case "Vector3":
                    sb.AppendLine(
                        $"                Vector3 {variableName} = new Vector3(ReadFloat32(data, {offset}), "
                            + $"ReadFloat32(data, {offset + 4}), ReadFloat32(data, {offset + 8}));"
                    );
                    break;
                case "Quaternion":
                    sb.AppendLine(
                        $"                Quaternion {variableName} = new Quaternion(ReadFloat32(data, {offset}), "
                            + $"ReadFloat32(data, {offset + 4}), ReadFloat32(data, {offset + 8}), ReadFloat32(data, "
                            + $"{offset + 12}));"
                    );
                    break;
                case "InputPose":
                    sb.AppendLine(
                        $"                InputPose {variableName} = new InputPose(new Vector3(ReadFloat32(data, "
                            + $"{offset}), ReadFloat32(data, {offset + 4}), ReadFloat32(data, {offset + 8})), new "
                            + $"Quaternion(ReadFloat32(data, {offset + 12}), ReadFloat32(data, {offset + 16}), "
                            + $"ReadFloat32(data, {offset + 20}), ReadFloat32(data, {offset + 24})));"
                    );
                    break;
                default:
                    sb.AppendLine($"                InputValue {variableName} = InputValue.None;");
                    break;
            }
        }

        private static string ValueTypeToManagedType(string valueType)
        {
            switch (valueType)
            {
                case "Button":
                    return "bool";
                case "Axis":
                    return "float";
                case "Vector2":
                    return "Vector2";
                case "Vector3":
                    return "Vector3";
                case "Quaternion":
                    return "Quaternion";
                case "Pose":
                    return "InputPose";
                case "None":
                case "PassThrough":
                case "InputValue":
                    return "InputValue";
                default:
                    return SanitizeIdentifier(valueType);
            }
        }

        private static string ValueTypeToDescriptor(string valueType)
        {
            switch (valueType)
            {
                case "Button":
                    return "InputTypes.Button";
                case "Axis":
                    return "InputTypes.Axis";
                case "Vector2":
                    return "InputTypes.Vector2";
                case "Vector3":
                    return "InputTypes.Vector3";
                case "Quaternion":
                    return "InputTypes.Quaternion";
                case "Pose":
                    return "InputTypes.Pose";
                case "None":
                case "PassThrough":
                case "InputValue":
                    return "InputTypes.Value";
                default:
                    return "ValueTypes." + SanitizeIdentifier(valueType);
            }
        }

        private static bool IsBuiltInValueType(string valueType)
        {
            switch (valueType)
            {
                case "None":
                case "Button":
                case "Axis":
                case "Vector2":
                case "Vector3":
                case "Quaternion":
                case "Pose":
                case "PassThrough":
                case "InputValue":
                    return true;
                default:
                    return false;
            }
        }

        private static string FieldTypeToManagedType(string fieldType)
        {
            switch (NormalizeFieldType(fieldType))
            {
                case "bool":
                    return "bool";
                case "float":
                    return "float";
                case "int":
                    return "int";
                case "Vector2":
                    return "Vector2";
                case "Vector3":
                    return "Vector3";
                case "Quaternion":
                    return "Quaternion";
                case "InputPose":
                    return "InputPose";
                default:
                    return "InputValue";
            }
        }

        private static string NormalizeFieldType(string fieldType)
        {
            switch (fieldType)
            {
                case "Button":
                case "bool":
                case "Boolean":
                    return "bool";
                case "Axis":
                case "float":
                case "Single":
                    return "float";
                case "int":
                case "Int32":
                    return "int";
                case "Vector2":
                    return "Vector2";
                case "Vector3":
                    return "Vector3";
                case "Quaternion":
                    return "Quaternion";
                case "Pose":
                case "InputPose":
                    return "InputPose";
                default:
                    return "InputValue";
            }
        }

        private static int CustomValueSize(InputValueTypeInfo valueType)
        {
            int size = 0;
            foreach (InputValueFieldInfo field in valueType.Fields)
            {
                size += FieldSize(field.Type);
            }
            return size;
        }

        private static int FieldSize(string fieldType)
        {
            switch (NormalizeFieldType(fieldType))
            {
                case "bool":
                    return 1;
                case "float":
                    return 4;
                case "int":
                    return 4;
                case "Vector2":
                    return 8;
                case "Vector3":
                    return 12;
                case "Quaternion":
                    return 16;
                case "InputPose":
                    return 28;
                default:
                    return 0;
            }
        }

        private static string TypeIdLiteral(string name)
        {
            byte[] bytes = Encoding.UTF8.GetBytes("Acacia.InputValueType:" + name);
            ulong hash = XxHash64.Hash(bytes);
            return hash + "UL";
        }

        private static string SchemaHashLiteral(InputValueTypeInfo valueType)
        {
            List<byte> bytes = new List<byte>();
            bytes.AddRange(Encoding.UTF8.GetBytes("Acacia.InputValueSchema:" + valueType.Name));
            foreach (InputValueFieldInfo field in valueType.Fields)
            {
                bytes.Add(0);
                bytes.AddRange(Encoding.UTF8.GetBytes(field.Name));
                bytes.Add((byte)':');
                bytes.AddRange(Encoding.UTF8.GetBytes(NormalizeFieldType(field.Type)));
            }
            ulong hash = XxHash64.Hash(bytes.ToArray());
            return hash + "UL";
        }

        private static string ToParameterName(string name)
        {
            string identifier = SanitizeIdentifier(name).TrimStart('@');
            if (identifier.Length == 0)
            {
                return "_";
            }
            return char.ToLowerInvariant(identifier[0]) + identifier.Substring(1);
        }

        internal static string SanitizeIdentifier(string value)
        {
            if (string.IsNullOrEmpty(value))
            {
                return "_";
            }

            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < value.Length; i++)
            {
                char c = value[i];
                bool valid = i == 0 ? c == '_' || char.IsLetter(c) : c == '_' || char.IsLetterOrDigit(c);
                sb.Append(valid ? c : '_');
            }

            if (sb.Length == 0 || char.IsDigit(sb[0]))
            {
                sb.Insert(0, '_');
            }

            string identifier = sb.ToString();
            return
                SyntaxFacts.GetKeywordKind(identifier) != SyntaxKind.None
                || SyntaxFacts.GetContextualKeywordKind(identifier) != SyntaxKind.None
                ? "@" + identifier
                : identifier;
        }
    }
}
