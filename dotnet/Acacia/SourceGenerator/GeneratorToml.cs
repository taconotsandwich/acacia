namespace Acacia.SourceGenerator
{
    internal static class GeneratorToml
    {
        internal static bool TryReadStringAssignment(string line, string key, out string? value)
        {
            value = null;
            int equals = line.IndexOf('=');
            if (equals < 0 || line.Substring(0, equals).Trim() != key)
            {
                return false;
            }

            int firstQuote = line.IndexOf('"', equals + 1);
            int lastQuote = line.LastIndexOf('"');
            if (firstQuote < 0 || lastQuote <= firstQuote)
            {
                return false;
            }

            value = line.Substring(firstQuote + 1, lastQuote - firstQuote - 1);
            return true;
        }
    }
}
