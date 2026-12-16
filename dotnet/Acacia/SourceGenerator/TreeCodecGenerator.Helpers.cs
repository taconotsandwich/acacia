using System;
using System.Collections.Generic;
using System.Linq;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        internal sealed partial class Emitter
        {
            /// <summary>
            /// <c>WV_k</c> takes a list, set or dictionary as a read-only interface that both the
            /// collection and the Weaver's live view over a woven field implement, and an array as
            /// <c>IReadOnlyList&lt;T&gt;</c>, which the Weaver hands a woven array's snapshot to, so
            /// a woven field can be handed to it. <c>RV_k</c> returns a new collection the caller
            /// assigns; it takes the current value only when it reads into it or keeps its comparer.
            /// </summary>
            private void EmitHelper(Shape shape)
            {
                int k = _helpers[shape.Key];
                string parameter = ParameterCode(shape);
                _sb.AppendLine();
                _sb.Append("        private static object WV_")
                    .Append(k)
                    .Append('(')
                    .Append(parameter)
                    .AppendLine(" value, " + TreeWriterType + " w)");
                _sb.AppendLine("        {");
                switch (shape.Kind)
                {
                    case ShapeKind.Object:
                        WriteObject(shape);
                        break;
                    case ShapeKind.Reference:
                        WriteReference(shape);
                        break;
                    case ShapeKind.Array:
                    case ShapeKind.List:
                        WriteSequence(shape);
                        break;
                    case ShapeKind.Set:
                        WriteSet(shape);
                        break;
                    case ShapeKind.Dictionary:
                        WriteDictionary(shape);
                        break;
                    case ShapeKind.Nullable:
                        WriteNullable(shape);
                        break;
                }
                _sb.AppendLine("        }");
                if (shape.Kind == ShapeKind.Reference)
                    EmitNames(shape, k);
                _sb.AppendLine();
                _sb.Append("        private static ").Append(shape.Code).Append(" RV_").Append(k).Append("(object v, ");
                if (ReadsCurrent(shape))
                    _sb.Append(parameter).Append(" current, ");
                _sb.AppendLine(TreeReaderType + " r)");
                _sb.AppendLine("        {");
                if (shape.Kind != ShapeKind.Object || !shape.IsStruct)
                {
                    _sb.AppendLine("            if (" + TreeReaderType + ".IsNull(v))");
                    _sb.AppendLine("                return null;");
                }
                switch (shape.Kind)
                {
                    case ShapeKind.Object:
                        ReadObject(shape);
                        break;
                    case ShapeKind.Reference:
                        ReadReference(shape);
                        break;
                    case ShapeKind.Array:
                    case ShapeKind.List:
                        ReadSequence(shape);
                        break;
                    case ShapeKind.Set:
                        ReadSet(shape);
                        break;
                    case ShapeKind.Dictionary:
                        ReadDictionary(shape);
                        break;
                    case ShapeKind.Nullable:
                        ReadNullable(shape);
                        break;
                }
                _sb.AppendLine("        }");
            }

            /// <summary>The type the helpers of <paramref name="shape"/> take its value as.</summary>
            private static string ParameterCode(Shape shape) =>
                shape.Kind switch
                {
                    ShapeKind.Array or ShapeKind.List => "IReadOnlyList<" + shape.Element!.Code + ">",
                    ShapeKind.Set => "IReadOnlySet<" + shape.Element!.Code + ">",
                    ShapeKind.Dictionary => "IReadOnlyDictionary<" + shape.KeyCode + ", " + shape.Element!.Code + ">",
                    _ => shape.Code,
                };

            /// <summary>An array or list is always read into a new one, so its reader takes no current value.</summary>
            private static bool ReadsCurrent(Shape shape) =>
                shape.Kind != ShapeKind.Array && shape.Kind != ShapeKind.List;

            private void WriteObject(Shape shape)
            {
                int n = shape.Object!.Index;
                if (shape.IsStruct)
                    _sb.Append("            return W_").Append(n).AppendLine("(value, w);");
                else
                    _sb.Append("            return value is null ? " + TreeWriterType + ".Null() : W_")
                        .Append(n)
                        .AppendLine("(value, w);");
            }

            private void ReadObject(Shape shape)
            {
                int n = shape.Object!.Index;
                _sb.AppendLine("            Dictionary<string, object> table = " + TreeReaderType + ".TableOf(v);");
                if (shape.IsStruct)
                {
                    _sb.Append("            R_").Append(n).AppendLine("(ref current, table, r, 0);");
                    _sb.AppendLine("            return current;");
                    return;
                }
                _sb.Append("            ")
                    .Append(shape.Code)
                    .Append(" value = current ?? new ")
                    .Append(shape.Code)
                    .AppendLine("();");
                _sb.Append("            R_").Append(n).AppendLine("(ref value, table, r, 0);");
                _sb.AppendLine("            return value;");
            }

            /// <summary>
            /// The first time an object is written it gets the next <c>$id</c> and its
            /// <c>$type</c>; every later time it is <c>{"$ref": id}</c>. The runtime type must
            /// be one of the implementations the reference model lists.
            /// </summary>
            private void WriteReference(Shape shape)
            {
                _sb.AppendLine("            if (value is null)");
                _sb.AppendLine("                return " + TreeWriterType + ".Null();");
                _sb.AppendLine("            long id;");
                _sb.AppendLine("            if (w.TryGetId(value, out id))");
                _sb.AppendLine("                return " + TreeWriterType + ".Reference(id);");
                foreach (ObjectModel implementer in shape.Implementers)
                {
                    _sb.Append("            if (value.GetType() == typeof(").Append(implementer.Code).AppendLine("))");
                    _sb.AppendLine("            {");
                    _sb.AppendLine("                id = w.AddId(value);");
                    _sb.Append("                return " + TreeWriterType + ".Identify(W_")
                        .Append(implementer.Index)
                        .Append("((")
                        .Append(implementer.Code)
                        .Append(")value, w), id, ")
                        .Append(GeneratorStrings.Quote(implementer.Canonical))
                        .AppendLine(");");
                    _sb.AppendLine("            }");
                }
                _sb.Append("            throw " + TreeWriterType + ".UnknownImplementation(value, ")
                    .Append(GeneratorStrings.Quote(shape.Contract))
                    .AppendLine(");");
            }

            /// <summary>
            /// A <c>$ref</c> resolves to the object it names, read first from the table that holds
            /// its <c>$id</c> when that comes later in the tree. Otherwise <c>$type</c> picks the
            /// implementation, by its canonical name or an old one <c>[FormerlyNamed]</c> gives,
            /// and it is registered under its <c>$id</c> before its fields are read, so a cycle
            /// back to it resolves. A data asset names it with <c>type</c> instead, by a full
            /// name or a short name <c>N_k</c> lists.
            /// </summary>
            private void ReadReference(Shape shape)
            {
                var taken = new HashSet<string>(
                    shape.Implementers.Select(implementer => implementer.Canonical),
                    StringComparer.Ordinal
                );
                string contract = GeneratorStrings.Quote(shape.Contract);
                _sb.AppendLine("            Dictionary<string, object> table = " + TreeReaderType + ".TableOf(v);");
                _sb.Append("            ").Append(shape.Code).AppendLine(" target;");
                _sb.Append("            if (r.TryResolve<")
                    .Append(shape.Code)
                    .Append(">(ref table, ")
                    .Append(contract)
                    .AppendLine(", out target))");
                _sb.AppendLine("                return target;");
                _sb.Append("            string type = r.TypeName(table, N_")
                    .Append(_helpers[shape.Key])
                    .AppendLine(");");
                _sb.AppendLine("            switch (type)");
                _sb.AppendLine("            {");
                foreach (ObjectModel implementer in shape.Implementers)
                {
                    _sb.Append("                case ")
                        .Append(GeneratorStrings.Quote(implementer.Canonical))
                        .AppendLine(":");
                    foreach (string former in implementer.Symbol.CanonicalNames().Skip(1).Where(taken.Add))
                        _sb.Append("                case ").Append(GeneratorStrings.Quote(former)).AppendLine(":");
                    _sb.AppendLine("                {");
                    _sb.Append("                    var o = new ").Append(implementer.Code).AppendLine("();");
                    _sb.AppendLine("                    int reserved = r.Register(table, o);");
                    _sb.Append("                    R_")
                        .Append(implementer.Index)
                        .AppendLine("(ref o, table, r, reserved);");
                    _sb.AppendLine("                    return o;");
                    _sb.AppendLine("                }");
                }
                _sb.AppendLine("                default:");
                _sb.Append("                    return r.UnknownType<")
                    .Append(shape.Code)
                    .Append(">(type, ")
                    .Append(contract)
                    .AppendLine(");");
                _sb.AppendLine("            }");
            }

            /// <summary>
            /// <c>N_k</c>: a short name and the canonical name of each implementation, in pairs,
            /// by which a data asset's <c>type</c> key names one: first every implementation's
            /// own short name, then the last segment of each old full name <c>[FormerlyNamed]</c> gives.
            /// </summary>
            private void EmitNames(Shape shape, int k)
            {
                _sb.AppendLine();
                _sb.Append("        private static readonly string[] N_").Append(k).Append(" = ");
                if (shape.Implementers.Count == 0)
                {
                    _sb.AppendLine("Array.Empty<string>();");
                    return;
                }
                IEnumerable<string> current = shape.Implementers.Select(implementer =>
                    NamePair(implementer.Symbol.Name, implementer)
                );
                IEnumerable<string> former = shape.Implementers.SelectMany(implementer =>
                    GeneratorTypes
                        .FormerNames(implementer.Symbol.OriginalDefinition)
                        .Select(name => NamePair(name.Substring(name.LastIndexOf('.') + 1), implementer))
                );
                _sb.Append("{ ").Append(string.Join(", ", current.Concat(former))).AppendLine(" };");
            }

            private static string NamePair(string shortName, ObjectModel implementer) =>
                GeneratorStrings.Quote(shortName) + ", " + GeneratorStrings.Quote(implementer.Canonical);

            private void WriteSequence(Shape shape)
            {
                _sb.AppendLine("            if (" + TreeWriterType + ".IsNull(value))");
                _sb.AppendLine("                return " + TreeWriterType + ".Null();");
                _sb.AppendLine("            var items = new List<object>(value.Count);");
                _sb.AppendLine("            for (int i = 0; i < value.Count; i++)");
                _sb.AppendLine("            {");
                AppendWriteElement(
                    "items.Add(" + Write(shape.Element!, "value[i]") + ");",
                    TreeWriterType + ".Index(i)"
                );
                _sb.AppendLine("            }");
                _sb.AppendLine("            return items;");
            }

            private void ReadSequence(Shape shape)
            {
                Shape element = shape.Element!;
                _sb.AppendLine("            List<object> items = " + TreeReaderType + ".ArrayOf(v);");
                string read = Read(element, "items[i]", Fresh(element));
                string store;
                if (shape.Kind == ShapeKind.Array)
                {
                    _sb.Append("            var result = new ").Append(element.Code).AppendLine("[items.Count];");
                    store = "result[i] = " + read + ";";
                }
                else
                {
                    _sb.Append("            var result = new ").Append(shape.Code).AppendLine("(items.Count);");
                    store = "result.Add(" + read + ");";
                }
                _sb.AppendLine("            for (int i = 0; i < items.Count; i++)");
                _sb.AppendLine("            {");
                AppendReadElement(store, TreeWriterType + ".Index(i)");
                _sb.AppendLine("            }");
                _sb.AppendLine("            return result;");
            }

            /// <summary>
            /// A set is an array. One of strings, enums or integers is sorted (null first,
            /// integers by value, strings by UTF-8 bytes); one of references is put in the
            /// order <c>TreeWriter.OrderReferenceSet</c> gives, so its ids do not depend on
            /// the order the objects were added in.
            /// </summary>
            private void WriteSet(Shape shape)
            {
                Shape element = shape.Element!;
                bool references = element.Kind == ShapeKind.Reference;
                _sb.AppendLine("            if (" + TreeWriterType + ".IsNull(value))");
                _sb.AppendLine("                return " + TreeWriterType + ".Null();");
                _sb.AppendLine("            var items = new List<object>(value.Count);");
                _sb.AppendLine("            int i = 0;");
                _sb.Append("            foreach (")
                    .Append(element.Code)
                    .Append(" item in ")
                    .Append(references ? "w.OrderReferenceSet(value, WV_" + Helper(element) + ")" : "value")
                    .AppendLine(")");
                _sb.AppendLine("            {");
                AppendWriteElement("items.Add(" + Write(element, "item") + ");", TreeWriterType + ".Index(i)");
                _sb.AppendLine("                i++;");
                _sb.AppendLine("            }");
                if (!references)
                    _sb.AppendLine("            " + TreeWriterType + ".SortSet(items);");
                _sb.AppendLine("            return items;");
            }

            private void ReadSet(Shape shape)
            {
                Shape element = shape.Element!;
                _sb.AppendLine("            List<object> items = " + TreeReaderType + ".ArrayOf(v);");
                _sb.Append("            var result = current is ")
                    .Append(shape.Code)
                    .Append(" existing ? new ")
                    .Append(shape.Code)
                    .Append("(existing.Comparer) : new ")
                    .Append(shape.Code)
                    .AppendLine("();");
                _sb.AppendLine("            for (int i = 0; i < items.Count; i++)");
                _sb.AppendLine("            {");
                AppendReadElement(
                    "if (!result.Add("
                        + Read(element, "items[i]", Fresh(element))
                        + ")) throw "
                        + TreeReaderType
                        + ".Duplicate(\"the element\");",
                    TreeWriterType + ".Index(i)"
                );
                _sb.AppendLine("            }");
                _sb.AppendLine("            return result;");
            }

            /// <summary>
            /// A dictionary is a table. Its keys are encoded and sorted first, so values are
            /// written in the order they are stored and every <c>$ref</c> follows its <c>$id</c>.
            /// </summary>
            private void WriteDictionary(Shape shape)
            {
                Shape value = shape.Element!;
                string entry = "KeyValuePair<string, " + value.Code + ">";
                _sb.AppendLine("            if (" + TreeWriterType + ".IsNull(value))");
                _sb.AppendLine("                return " + TreeWriterType + ".Null();");
                _sb.Append("            var entries = new List<").Append(entry).AppendLine(">(value.Count);");
                _sb.Append("            foreach (KeyValuePair<")
                    .Append(shape.KeyCode)
                    .Append(", ")
                    .Append(value.Code)
                    .AppendLine("> pair in value)");
                _sb.Append("                entries.Add(new ")
                    .Append(entry)
                    .Append('(')
                    .Append(WriteKey(shape, "pair.Key"))
                    .AppendLine(", pair.Value));");
                _sb.AppendLine("            " + TreeWriterType + ".SortByKey(entries);");
                _sb.AppendLine("            var table = new Dictionary<string, object>(entries.Count);");
                _sb.Append("            foreach (").Append(entry).AppendLine(" entry in entries)");
                _sb.AppendLine("            {");
                AppendWriteElement(
                    "table.Add(entry.Key, " + Write(value, "entry.Value") + ");",
                    TreeWriterType + ".Key(entry.Key)"
                );
                _sb.AppendLine("            }");
                _sb.AppendLine("            return table;");
            }

            private void ReadDictionary(Shape shape)
            {
                Shape value = shape.Element!;
                _sb.AppendLine("            Dictionary<string, object> table = " + TreeReaderType + ".TableOf(v);");
                _sb.Append("            var result = current is ")
                    .Append(shape.Code)
                    .Append(" existing ? new ")
                    .Append(shape.Code)
                    .Append("(table.Count, existing.Comparer) : new ")
                    .Append(shape.Code)
                    .AppendLine("(table.Count);");
                _sb.AppendLine("            foreach (KeyValuePair<string, object> entry in table)");
                _sb.AppendLine("            {");
                AppendReadElement(
                    "if (!result.TryAdd("
                        + ReadKey(shape, "entry.Key")
                        + ", "
                        + Read(value, "entry.Value", Fresh(value))
                        + ")) throw "
                        + TreeReaderType
                        + ".Duplicate(\"the key\");",
                    TreeWriterType + ".Key(entry.Key)"
                );
                _sb.AppendLine("            }");
                _sb.AppendLine("            return result;");
            }

            private void WriteNullable(Shape shape)
            {
                _sb.Append("            return value.HasValue ? ")
                    .Append(Write(shape.Element!, "value.GetValueOrDefault()"))
                    .AppendLine(" : " + TreeWriterType + ".Null();");
            }

            private void ReadNullable(Shape shape)
            {
                Shape inner = shape.Element!;
                string current =
                    inner.Kind == ShapeKind.Leaf
                        ? "default"
                        : "current.HasValue ? current.GetValueOrDefault() : " + Fresh(inner);
                _sb.Append("            return ").Append(Read(inner, "v", current)).AppendLine(";");
            }

            private static string WriteKey(Shape shape, string key) =>
                shape.Keys switch
                {
                    KeyKind.Enum => TreeWriterType + ".EnumKeyOf(" + key + ")",
                    KeyKind.Integer => TreeWriterType + ".KeyOf((long)" + key + ")",
                    _ => TreeWriterType + ".KeyOf(" + key + ")",
                };

            private string ReadKey(Shape shape, string key) =>
                shape.Keys switch
                {
                    KeyKind.String => TreeReaderType + ".StringKey(" + key + ")",
                    KeyKind.Enum => shape.KeyFormerMembers.Length == 0
                        ? TreeReaderType + ".EnumKey<" + shape.KeyCode + ">(" + key + ")"
                        : TreeReaderType
                            + ".EnumKey<"
                            + shape.KeyCode
                            + ">("
                            + key
                            + ", "
                            + FormerMembers(shape.KeyCode, shape.KeyFormerMembers)
                            + ")",
                    KeyKind.UInt64 => TreeReaderType + ".UInt64Key(" + key + ")",
                    _ => shape.KeyCode == "long"
                        ? TreeReaderType + ".IntegerKey(" + key + ")"
                        : "checked((" + shape.KeyCode + ")" + TreeReaderType + ".IntegerKey(" + key + "))",
                };

            private void AppendWriteElement(string statement, string segment)
            {
                _sb.AppendLine("                try");
                _sb.AppendLine("                {");
                _sb.Append("                    ").AppendLine(statement);
                _sb.AppendLine("                }");
                _sb.AppendLine("                catch (Exception e) when (" + TreeWriterType + ".IsValueError(e))");
                _sb.AppendLine("                {");
                _sb.Append("                    throw " + TreeWriterType + ".Fail(e, ")
                    .Append(segment)
                    .AppendLine(");");
                _sb.AppendLine("                }");
            }

            private void AppendReadElement(string statement, string segment)
            {
                _sb.AppendLine("                try");
                _sb.AppendLine("                {");
                _sb.Append("                    ").AppendLine(statement);
                _sb.AppendLine("                }");
                _sb.AppendLine("                catch (Exception e) when (" + TreeReaderType + ".IsValueError(e))");
                _sb.AppendLine("                {");
                _sb.Append("                    throw r.Element(e, ").Append(segment).AppendLine(");");
                _sb.AppendLine("                }");
            }
        }
    }
}
