using System.Text;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static bool HasFieldAttribute(SerializableFieldInfo field, string kind)
        {
            foreach (FieldAttributeData attribute in field.Attributes)
            {
                if (attribute.Kind == kind)
                    return true;
            }
            return false;
        }

        private static string DescriptorAttributeParameterName(string name) =>
            name switch
            {
                "displayName" => "displayName",
                "minLines" => "minLines",
                "maxLines" => "maxLines",
                "showAlpha" => "showAlpha",
                "conditionField" => "field",
                "assetType" => "assetType",
                _ => name,
            };

        private static void AppendJsonProperty(StringBuilder sb, string name, string value)
        {
            AppendJsonPropertyName(sb, name);
            sb.Append(GeneratorStrings.JsonString(value));
        }

        private static void AppendJsonPropertyName(StringBuilder sb, string name)
        {
            sb.Append(GeneratorStrings.JsonString(name));
            sb.Append(':');
        }

        private static string GetNamespaceName(string fullyQualifiedName)
        {
            int lastDot = fullyQualifiedName.LastIndexOf('.');
            return lastDot >= 0 ? fullyQualifiedName.Substring(0, lastDot) : string.Empty;
        }

        private static string DisplayNameFromField(string name)
        {
            if (string.IsNullOrEmpty(name))
                return name;

            StringBuilder sb = new StringBuilder();
            bool previousWasLower = false;
            foreach (char ch in name)
            {
                if (ch == '_' || ch == '-')
                {
                    if (sb.Length > 0 && sb[sb.Length - 1] != ' ')
                        sb.Append(' ');
                    previousWasLower = false;
                    continue;
                }

                if (char.IsUpper(ch) && previousWasLower)
                    sb.Append(' ');
                sb.Append(ch);
                previousWasLower = char.IsLower(ch) || char.IsDigit(ch);
            }

            if (sb.Length == 0)
                return name;

            sb[0] = char.ToUpperInvariant(sb[0]);
            return sb.ToString();
        }
    }
}
