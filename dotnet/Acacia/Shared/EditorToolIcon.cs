namespace Acacia.Shared
{
    internal static class EditorToolIcon
    {
        internal static bool IsBuiltin(string? icon)
        {
            const string prefix = "builtin:";
            if (
                icon is null
                || !icon.StartsWith(prefix, System.StringComparison.Ordinal)
                || icon.Length == prefix.Length
            )
            {
                return false;
            }
            for (int index = prefix.Length; index < icon.Length; index++)
            {
                char c = icon[index];
                if (!(c >= 'a' && c <= 'z') && !(c >= '0' && c <= '9') && c != '-')
                    return false;
            }
            return true;
        }
    }
}
