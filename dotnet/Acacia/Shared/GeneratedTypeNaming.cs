using System;
using System.Globalization;
using System.Text;

#if ACACIA_SOURCE_GENERATOR
using Acacia.SourceGenerator;
#endif

namespace Acacia.Shared
{
    /// <summary>
    /// Shared generated type naming rules between the source generator and IL weaver.
    /// </summary>
    internal static class GeneratedTypeNaming
    {
        internal const string ModuleFacadeRootNamespace = "Acacia.Generated.Modules";
        internal const string ModuleFacadeTypeName = "AcaciaGeneratedModule";
        internal const string ForeignReferenceStorageNamespace = "Acacia.Generated.ForeignReferences";
        internal const string ReservedScriptMetadataPath = "__acacia";

        internal static string ModuleFacadeNamespace(string? assemblyName)
        {
            string effective = string.IsNullOrEmpty(assemblyName) ? "GameAssembly" : assemblyName!;
            ulong hash = XxHash64.Hash(Encoding.UTF8.GetBytes(effective));
            string suffix = ((uint)hash).ToString("x8", CultureInfo.InvariantCulture);
            return $"{ModuleFacadeRootNamespace}.{SanitizeNamespaceSegment(effective)}_{suffix}";
        }

        internal static string SanitizeNamespaceSegment(string value)
        {
            var sb = new StringBuilder(value.Length);
            foreach (char c in value)
                sb.Append(char.IsLetterOrDigit(c) || c == '_' ? c : '_');
            if (sb.Length == 0 || char.IsDigit(sb[0]))
                sb.Insert(0, '_');
            return sb.ToString();
        }

        internal static string ForeignReferenceStorageName(ulong typeId) =>
            "Reference_" + typeId.ToString("X16", CultureInfo.InvariantCulture);
    }
}
