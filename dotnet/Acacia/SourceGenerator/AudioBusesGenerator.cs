using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// Compiles the project's audio bus graph into typed bus IDs.
    ///
    /// The graph is the `buses` list of the typed mixer settings,
    /// `settings/project/audio_mixer.acaciadata`, the document the runtime mixer
    /// reads and the editor edits. It reaches the compiler as an AdditionalFile,
    /// so editing it updates the generated class in the IDE rather than at the
    /// next player build.
    ///
    /// Bus identity follows the runtime's rules, which `audio_bus_gen.rs` shares:
    /// Master is the implicit root at id 0; a bus without an `id` takes the next
    /// one in document order that no bus claims and no `[[retired_buses]]` entry
    /// held; a document with no `buses` key has the default buses. Only `name`
    /// and `id` are read; routing (`parent`, `volume_db`) belongs to the mixer.
    /// </summary>
    [Generator]
    public sealed class AudioBusesGenerator : IIncrementalGenerator
    {
        private const string ConfigPath = "settings/project/audio_mixer.acaciadata";
        private const string BusTable = "buses";
        private const string RetiredBusTable = "retired_buses";
        private const string MasterBusName = "Master";
        private const string GeneratedClassName = "ProjectAudioBuses";

        /// <summary>
        /// Highest id a project may claim. Everything above it belongs to the
        /// engine, which reserves the range for buses it defines itself.
        /// </summary>
        private const long ProjectBusIdMax = 9_999;

        /// <summary>The buses of a document with no `buses` key, as `AudioMixerSettings` declares them.</summary>
        private static readonly string[] DefaultBusNames = { "Music", "SFX", "Voice", "UI" };

        private static readonly DiagnosticDescriptor InvalidConfiguration = new DiagnosticDescriptor(
            "ACACIA501",
            "Invalid audio mixer configuration",
            "Audio mixer configuration in '{0}' is invalid: {1}",
            "Acacia.Audio",
            DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<ParseResult> configurations = context.AdditionalTextsProvider
                .Where(static file => IsAudioMixerConfig(file.Path))
                .Select(static (file, cancellationToken) =>
                    Parse(file.Path, file.GetText(cancellationToken)?.ToString()));

            // The generated class is named after the project's own namespace,
            // which MSBuild surfaces as build_property.RootNamespace.
            IncrementalValueProvider<string> namespaceProvider =
                context.AnalyzerConfigOptionsProvider.Select(
                    static (provider, _) => GeneratorNaming.ProjectNamespace(provider));

            IncrementalValueProvider<bool> hasAudioApi = context.CompilationProvider.Select(
                static (compilation, _) =>
                    compilation.GetTypeByMetadataName("Acacia.Engine.AudioMixer") is not null);

            context.RegisterSourceOutput(
                configurations.Collect().Combine(namespaceProvider).Combine(hasAudioApi),
                static (production, input) =>
                {
                    if (input.Right)
                        Emit(production, input.Left.Left, input.Left.Right);
                });
        }

        /// <summary>
        /// Whether an AdditionalFile is the project's mixer settings. The assets
        /// glob brings in every other `.acaciadata`, so the match is on the
        /// project-relative path, whole path segments only.
        /// </summary>
        private static bool IsAudioMixerConfig(string path)
        {
            string normalized = path.Replace('\\', '/');
            if (!normalized.EndsWith(ConfigPath, StringComparison.OrdinalIgnoreCase))
            {
                return false;
            }
            int start = normalized.Length - ConfigPath.Length;
            return start == 0 || normalized[start - 1] == '/';
        }

        private static ParseResult Parse(string path, string? text)
        {
            if (text == null)
            {
                return new ParseResult(path, ImmutableArray<Bus>.Empty, null);
            }

            var declared = new List<DeclaredBus>();
            var retired = new HashSet<long>();
            Section section = Section.Root;
            bool busesDeclared = false;
            string? name = null;
            long? id = null;

            string? CloseSection()
            {
                Section closing = section;
                string? closingName = name?.Trim();
                long? closingId = id;
                section = Section.Other;
                name = null;
                id = null;

                if (closing == Section.Bus)
                {
                    if (string.IsNullOrEmpty(closingName))
                    {
                        return $"every [[{BusTable}]] table requires a string 'name'";
                    }
                    declared.Add(new DeclaredBus(closingName!, closingId));
                }
                else if (closing == Section.RetiredBus)
                {
                    if (closingId == null)
                    {
                        return $"every [[{RetiredBusTable}]] table requires an integer 'id'";
                    }
                    retired.Add(closingId.Value);
                }
                return null;
            }

            foreach (string line in text.Split('\n'))
            {
                string trimmed = line.Trim();
                if (GeneratorToml.TryReadTableHeader(trimmed, out string? table, out bool isArrayElement))
                {
                    string? error = CloseSection();
                    if (error != null)
                    {
                        return new ParseResult(path, ImmutableArray<Bus>.Empty, error);
                    }
                    if (isArrayElement && table == BusTable)
                    {
                        section = Section.Bus;
                        busesDeclared = true;
                    }
                    else if (isArrayElement && table == RetiredBusTable)
                    {
                        section = Section.RetiredBus;
                    }
                    continue;
                }
                if (section == Section.Root)
                {
                    if (TryReadInlineArray(trimmed, BusTable, out bool busesEmpty))
                    {
                        if (!busesEmpty)
                        {
                            return new ParseResult(path, ImmutableArray<Bus>.Empty, InlineArrayError(BusTable));
                        }
                        busesDeclared = true;
                    }
                    else if (TryReadInlineArray(trimmed, RetiredBusTable, out bool retiredEmpty) && !retiredEmpty)
                    {
                        return new ParseResult(path, ImmutableArray<Bus>.Empty, InlineArrayError(RetiredBusTable));
                    }
                }
                else if (section == Section.Bus
                    && GeneratorToml.TryReadStringAssignment(trimmed, "name", out string? parsedName))
                {
                    name = parsedName;
                }
                else if (section != Section.Other
                    && GeneratorToml.TryReadIntegerAssignment(trimmed, "id", out long parsedId))
                {
                    id = parsedId;
                }
            }

            string? closeError = CloseSection();
            if (closeError != null)
            {
                return new ParseResult(path, ImmutableArray<Bus>.Empty, closeError);
            }
            if (!busesDeclared)
            {
                declared.AddRange(DefaultBusNames.Select(static bus => new DeclaredBus(bus, null)));
            }
            return Resolve(path, declared, retired);
        }

        /// <summary>
        /// Whether a line assigns <paramref name="key"/> an array in place, and
        /// whether that array is empty. An empty one is how a settings writer
        /// spells a list with no entries; anything else would need a TOML value
        /// parser this line reader does not have.
        /// </summary>
        private static bool TryReadInlineArray(string line, string key, out bool isEmpty)
        {
            isEmpty = false;
            int equals = line.IndexOf('=');
            if (equals < 0 || line.Substring(0, equals).Trim() != key)
            {
                return false;
            }
            string value = line.Substring(equals + 1);
            int comment = value.IndexOf('#');
            if (comment >= 0)
            {
                value = value.Substring(0, comment);
            }
            isEmpty = value.Replace(" ", string.Empty).Replace("\t", string.Empty) == "[]";
            return true;
        }

        private static string InlineArrayError(string table) => $"write '{table}' as [[{table}]] tables";

        private static ParseResult Resolve(string path, List<DeclaredBus> declared, HashSet<long> retired)
        {
            var claimed = new HashSet<long>(retired);
            foreach (DeclaredBus bus in declared)
            {
                if (bus.Id != null)
                {
                    claimed.Add(bus.Id.Value);
                }
            }

            ParseResult Failed(string error) => new ParseResult(path, ImmutableArray<Bus>.Empty, error);

            var buses = ImmutableArray.CreateBuilder<Bus>();
            buses.Add(new Bus(MasterBusName, 0, MasterBusName));
            long nextId = 1;
            foreach (DeclaredBus bus in declared)
            {
                if (bus.Name == MasterBusName)
                {
                    return Failed($"audio bus name '{MasterBusName}' is reserved for the root mixer bus");
                }
                if (bus.Id != null && retired.Contains(bus.Id.Value))
                {
                    return Failed($"active audio bus '{bus.Name}' uses retired id {bus.Id}");
                }
                long id;
                if (bus.Id != null)
                {
                    id = bus.Id.Value;
                }
                else
                {
                    while (claimed.Contains(nextId))
                    {
                        nextId++;
                    }
                    id = nextId++;
                }
                if (id < 1 || id > ProjectBusIdMax)
                {
                    return Failed($"audio bus '{bus.Name}' id {id} is outside the project range 1..={ProjectBusIdMax}");
                }
                if (!TryBusProperty(bus.Name, out string property))
                {
                    return Failed($"audio bus name '{bus.Name}' generates no C# property name");
                }
                buses.Add(new Bus(bus.Name, (uint)id, property));
            }
            return new ParseResult(path, buses.ToImmutable(), null);
        }

        private static void Emit(
            SourceProductionContext context,
            ImmutableArray<ParseResult> results,
            string generatedNamespace)
        {
            var buses = new List<Bus>();
            var ids = new HashSet<uint>();
            var properties = new HashSet<string>(StringComparer.Ordinal);

            foreach (ParseResult result in results.OrderBy(result => result.Path, StringComparer.Ordinal))
            {
                if (result.Error != null)
                {
                    Report(context, result.Path, result.Error);
                    continue;
                }
                foreach (Bus bus in result.Buses)
                {
                    if (!ids.Add(bus.Id))
                    {
                        Report(context, result.Path, $"audio bus id {bus.Id} is declared more than once");
                        continue;
                    }
                    if (!properties.Add(bus.Property))
                    {
                        Report(
                            context,
                            result.Path,
                            $"audio bus property '{bus.Property}' is generated more than once");
                        continue;
                    }
                    buses.Add(bus);
                }
            }

            // A project without mixer settings has no bus IDs to name. Emitting
            // an empty class would put a type in the user's namespace that says
            // nothing and cannot be removed by deleting the file.
            if (buses.Count == 0)
            {
                return;
            }

            context.AddSource(
                GeneratedClassName + ".g.cs",
                SourceText.From(EmitBuses(buses, generatedNamespace), Encoding.UTF8));
        }

        private static void Report(SourceProductionContext context, string path, string error) =>
            context.ReportDiagnostic(Diagnostic.Create(InvalidConfiguration, Location.None, path, error));

        private static string EmitBuses(List<Bus> buses, string generatedNamespace)
        {
            var source = new StringBuilder();
            source.AppendLine("// <auto-generated/>");
            source.AppendLine("using Acacia.Engine;");
            source.AppendLine();
            source.Append("namespace ").Append(generatedNamespace).AppendLine(";");
            source.AppendLine();
            source.Append("public static class ").AppendLine(GeneratedClassName);
            source.AppendLine("{");
            foreach (Bus bus in buses)
            {
                string documented = GeneratorStrings.EscapeXml(bus.Name);
                source.Append("    /// <summary>Generated ID for the ").Append(documented)
                    .AppendLine(" audio bus.</summary>");
                source.Append("    public static AudioBusId ").Append(bus.Property)
                    .Append(" => new(").Append(bus.Id.ToString(CultureInfo.InvariantCulture))
                    .AppendLine("u);");
                source.Append("    /// <summary>Typed handle for the ").Append(documented)
                    .AppendLine(" audio bus.</summary>");
                source.Append("    public static AudioBus ").Append(bus.Property)
                    .Append("Bus => AudioMixer.GetBus(").Append(bus.Property).AppendLine(");");
                source.AppendLine();
            }
            source.AppendLine("}");
            return source.ToString();
        }

        /// <summary>
        /// Turn a bus name into a C# property name: split on everything that is
        /// not ASCII alphanumeric, PascalCase each word, and prefix `Bus` when
        /// the result would start with a digit. Fails on a name with no
        /// alphanumerics at all, which would leave nothing to call the property.
        /// </summary>
        private static bool TryBusProperty(string name, out string property)
        {
            var result = new StringBuilder();
            var word = new StringBuilder();
            foreach (char character in name)
            {
                if (IsAsciiAlphanumeric(character))
                {
                    word.Append(character);
                }
                else
                {
                    PushPascalWord(result, word);
                }
            }
            PushPascalWord(result, word);

            if (result.Length == 0)
            {
                property = string.Empty;
                return false;
            }
            if (result[0] >= '0' && result[0] <= '9')
            {
                result.Insert(0, "Bus");
            }
            property = result.ToString();
            return true;
        }

        private static void PushPascalWord(StringBuilder result, StringBuilder word)
        {
            if (word.Length == 0)
            {
                return;
            }
            result.Append(char.ToUpperInvariant(word[0]));
            for (int index = 1; index < word.Length; index++)
            {
                result.Append(char.ToLowerInvariant(word[index]));
            }
            word.Clear();
        }

        private static bool IsAsciiAlphanumeric(char character) =>
            (character >= '0' && character <= '9')
            || (character >= 'a' && character <= 'z')
            || (character >= 'A' && character <= 'Z');

        private enum Section
        {
            Root,
            Bus,
            RetiredBus,
            Other,
        }

        private sealed class DeclaredBus
        {
            internal DeclaredBus(string name, long? id)
            {
                Name = name;
                Id = id;
            }

            internal string Name { get; }
            internal long? Id { get; }
        }

        private sealed class ParseResult
        {
            internal ParseResult(string path, ImmutableArray<Bus> buses, string? error)
            {
                Path = path;
                Buses = buses;
                Error = error;
            }

            internal string Path { get; }
            internal ImmutableArray<Bus> Buses { get; }
            internal string? Error { get; }
        }

        private sealed class Bus
        {
            internal Bus(string name, uint id, string property)
            {
                Name = name;
                Id = id;
                Property = property;
            }

            internal string Name { get; }
            internal uint Id { get; }
            internal string Property { get; }
        }
    }
}
