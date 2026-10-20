using System.Text;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        // Shared tagged, length-delimited field framing for generated scripts
        // and windows. A field's unknown payload can be skipped independently.
        private static void AppendBinaryFieldHelpers(StringBuilder sb) => sb.AppendLine(@"            private static void WriteField(BinaryWriter writer, string name, Action<BinaryWriter> writeValue)
            {
                writer.Write(name);
                using var tmp = new MemoryStream();
                using var tw = new BinaryWriter(tmp);
                writeValue(tw);
                tw.Flush();
                var bytes = tmp.ToArray();
                writer.Write(bytes.Length);
                writer.Write(bytes);
            }
            private static void SkipFields(BinaryReader reader, int fieldCount)
            {
                for (int i = 0; i < fieldCount; i++)
                {
                    reader.ReadString();
                    int len = reader.ReadInt32();
                    if (len > 0) reader.ReadBytes(len);
                }
            }");

        private static void AppendWindowGraphHelpers(StringBuilder sb) => sb.AppendLine(@"            private static int ReadCount(BinaryReader reader)
            {
                int count = reader.ReadInt32();
                if (count < 0 || count > 16 * 1024 * 1024 || count > reader.BaseStream.Length - reader.BaseStream.Position)
                    throw new InvalidDataException(""Invalid window state length/count."");
                return count;
            }
            private sealed class WriteContext
            {
                private readonly Dictionary<object, int> objects = new(ReferenceEqualityComparer.Instance);
                internal bool Begin(BinaryWriter writer, object? value, Type expected)
                {
                    if (value is null) { writer.Write(0); return false; }
                    if (value.GetType() != expected) throw new InvalidDataException(""Polymorphic window state is unsupported."");
                    if (objects.TryGetValue(value, out int id)) { writer.Write(id); return false; }
                    id = checked(objects.Count + 1);
                    objects.Add(value, id);
                    writer.Write(-id);
                    return true;
                }
            }
            private sealed class ReadContext
            {
                private readonly List<object> objects = new();
                internal void Add(int id, object value)
                {
                    if (id != objects.Count + 1) throw new InvalidDataException(""Invalid window object id."");
                    objects.Add(value);
                }
                internal T Find<T>(int id) where T : class =>
                    id > 0 && id <= objects.Count && objects[id - 1] is T value ? value :
                        throw new InvalidDataException(""Invalid window object reference."");
            }
            private static byte ComparerTag<T>(IEqualityComparer<T> comparer)
            {
                if (ReferenceEquals(comparer, EqualityComparer<T>.Default)) return 0;
                if (typeof(T) == typeof(string))
                {
                    if (ReferenceEquals(comparer, StringComparer.Ordinal)) return 1;
                    if (ReferenceEquals(comparer, StringComparer.OrdinalIgnoreCase)) return 2;
                }
                throw new InvalidDataException(""Window state collections require the default, ordinal or ordinal-ignore-case comparer."");
            }
            private static IEqualityComparer<T> ReadComparer<T>(BinaryReader reader)
            {
                byte tag = reader.ReadByte();
                if (tag == 0) return EqualityComparer<T>.Default;
                if (typeof(T) == typeof(string) && tag is 1 or 2)
                    return (IEqualityComparer<T>)(object)(tag == 1 ? StringComparer.Ordinal : StringComparer.OrdinalIgnoreCase);
                throw new InvalidDataException(""Invalid window collection comparer."");
            }");
    }
}
