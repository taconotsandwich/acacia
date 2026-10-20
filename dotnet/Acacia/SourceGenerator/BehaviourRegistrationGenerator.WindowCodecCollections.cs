using System.Text;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static void AppendWindowCollectionWrite(StringBuilder sb, WindowValueModel value)
        {
            if (value.Kind == "Dictionary" || value.Kind == "HashSet")
                sb.AppendLine("tw.Write(ComparerTag(value.Comparer));");
            sb.AppendLine("tw.Write(value." + (value.Kind == "array" ? "Length" : "Count") + ");");
            if (value.Kind == "Dictionary")
                sb.AppendLine($"foreach (var pair in value) {{ Write_{value.Arguments[0].Index}(tw, pair.Key, context); Write_{value.Arguments[1].Index}(tw, pair.Value, context); }}");
            else
                sb.AppendLine($"foreach (var item in value) Write_{value.Arguments[0].Index}(tw, item, context);");
        }

        private static void AppendWindowCollectionRead(StringBuilder sb, WindowValueModel value)
        {
            string element = value.Arguments[0].Code;
            if (value.Kind == "Dictionary" || value.Kind == "HashSet")
                sb.AppendLine($"var comparer = ReadComparer<{element}>(reader);");
            sb.AppendLine("int count = ReadCount(reader);");
            string construction = value.Kind == "array" ? WindowArrayConstruction((IArrayTypeSymbol)value.Type) :
                value.Kind == "List" ? $"new {value.Code}(count)" : $"new {value.Code}(comparer)";
            sb.AppendLine($"var value = {construction}; context.Add(-id, value);");
            string read = $"Read_{value.Arguments[0].Index}(reader, context)";
            if (value.Kind == "array") sb.AppendLine($"for (int i = 0; i < count; i++) value[i] = {read};");
            else if (value.Kind == "Dictionary")
                sb.AppendLine($"for (int i = 0; i < count; i++) value.Add({read}, Read_{value.Arguments[1].Index}(reader, context));");
            else if (value.Kind == "HashSet")
                sb.AppendLine($"for (int i = 0; i < count; i++) if (!value.Add({read})) throw new InvalidDataException(\"Duplicate set item.\");");
            else sb.AppendLine($"for (int i = 0; i < count; i++) value.Add({read});");
        }

        private static string WindowArrayConstruction(IArrayTypeSymbol array)
        {
            ITypeSymbol element = array.ElementType;
            string suffix = string.Empty;
            while (element is IArrayTypeSymbol nested)
            {
                suffix += "[]";
                element = nested.ElementType;
            }
            return "new " + element.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat) + "[count]" + suffix;
        }
    }
}
