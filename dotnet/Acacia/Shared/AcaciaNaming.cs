using System.Text;

namespace Acacia.Shared
{
    internal static class AcaciaNaming
    {
        /// <summary>
        /// The key a serialized field called <paramref name="name"/> is stored under in a value
        /// tree, a data asset file, an inspector manifest or a renderer setting: the name in
        /// snake_case with one leading underscore dropped, so <c>_sampleCount</c>,
        /// <c>sampleCount</c> and <c>SampleCount</c> all store as <c>sample_count</c>. The
        /// underscore marks a private field, it is not part of the name. This is separate from
        /// <see cref="ToSnakeCase"/>, which also names types and canonical identifiers where an
        /// underscore belongs to the name.
        /// </summary>
        internal static string StoredKey(string name) =>
            ToSnakeCase(name.Length > 1 && name[0] == '_' ? name.Substring(1) : name);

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
