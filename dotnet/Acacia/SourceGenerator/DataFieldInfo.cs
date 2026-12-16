// Roslyn incremental source generator that discovers concrete AcaciaDataAsset
// subclasses and emits managed/native data type registration.

namespace Acacia.SourceGenerator
{
    /// <summary>A manifest field: its name and its <c>acacia_api_desc::FieldType</c> <c>{"kind":...}</c> tag.</summary>
    internal sealed class DataFieldInfo
    {
        public string Name { get; }

        /// <summary>The key the tree codec stores the field under.</summary>
        public string Key => Acacia.Shared.AcaciaNaming.StoredKey(Name);

        public string TypeTagJson { get; }

        public DataFieldInfo(string name, string typeTagJson)
        {
            Name = name;
            TypeTagJson = typeTagJson;
        }
    }
}
