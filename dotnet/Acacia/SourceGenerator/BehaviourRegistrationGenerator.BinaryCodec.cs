using System.Text;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        // Tagged, length-delimited field framing for generated scripts. A
        // field's unknown payload can be skipped independently.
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
    }
}
