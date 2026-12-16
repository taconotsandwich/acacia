using System.Text;

namespace Acacia.Shared
{
    internal static class AcaciaNaming
    {
        internal static string ToSnakeCase(string name, bool splitAcronyms = false)
        {
            if (string.IsNullOrEmpty(name))
                return name;

            var builder = new StringBuilder(name.Length + 4);
            for (int index = 0; index < name.Length; index++)
            {
                char character = name[index];
                if (char.IsUpper(character))
                {
                    if (
                        index > 0
                        && (
                            splitAcronyms
                            || (char.IsLetterOrDigit(name[index - 1]) && !char.IsUpper(name[index - 1]))
                            || (
                                index + 1 < name.Length
                                && char.IsUpper(name[index - 1])
                                && char.IsLower(name[index + 1])
                            )
                        )
                    )
                    {
                        builder.Append('_');
                    }

                    builder.Append(char.ToLowerInvariant(character));
                }
                else
                {
                    builder.Append(character);
                }
            }

            return builder.ToString();
        }
    }
}
