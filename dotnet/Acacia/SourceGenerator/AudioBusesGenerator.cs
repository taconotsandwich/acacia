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
    /// The graph is authored as `settings/project/audio_mixer.toml` and reaches
    /// the compiler as an AdditionalFile, so editing it updates the generated
    /// class in the IDE rather than at the next player build. Only `name` and
    /// `id` are read; routing (`parent`, `volume_db`) belongs to the mixer, and
    /// `[[retired_buses]]` exists to keep ids from being reused, not to name
    /// anything.
    /// </summary>
    [Generator]
    public sealed class AudioBusesGenerator : IIncrementalGenerator
    {
        private const string ConfigFileName = "audio_mixer.toml";
        private const string BusTable = "buses";
        private const string GeneratedClassName = "ProjectAudioBuses";

        /// <summary>
        /// Highest id a project may claim. Everything above it belongs to the
        /// engine, which reserves the range for buses it defines itself.
        /// </summary>
        private const long ProjectBusIdMax = 9_999;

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
        /// Whether an AdditionalFile is the mixer graph: its file name, and not
        /// merely the tail of a longer name, is `audio_mixer.toml`.
        /// </summary>
        private static bool IsAudioMixerConfig(string path)
        {
            if (!path.EndsWith(ConfigFileName, StringComparison.OrdinalIgnoreCase))
            {
                return false;
            }
            int start = path.Length - ConfigFileName.Length;
            return start == 0 || path[start - 1] == '/' || path[start - 1] == '\\';
        }

        private static ParseResult Parse(string path, string? text)
        {
            if (text == null)
            {
                return new ParseResult(path, ImmutableArray<Bus>.Empty, null);
            }

            var buses = ImmutableArray.CreateBuilder<Bus>();
            bool inBus = false;
            string? name = null;
            long? id = null;

            string? FlushBus()
            {
                if (!inBus)
                {
                    return null;
                }
                inBus = false;
                string? busName = name?.Trim();
                long? busId = id;
                name = null;
                id = null;

                if (string.IsNullOrEmpty(busName))
                {
                    return $"every [[{BusTable}]] table requires a string 'name'";
                }
                if (busId == null)
                {
                    return $"audio bus '{busName}' must declare an integer 'id'";
                }
                if (busId < 0 || busId > ProjectBusIdMax)
                {
                    return $"audio bus '{busName}' id {busId} is outside the project range 0..={ProjectBusIdMax}";
                }
                if (!TryBusProperty(busName!, out string property))
                {
                    return $"audio bus name '{busName}' generates no C# property name";
                }
                buses.Add(new Bus(busName!, (uint)busId.Value, property));
                return null;
            }

            foreach (string line in text.Split('\n'))
            {
                string trimmed = line.Trim();
                if (GeneratorToml.TryReadTableHeader(trimmed, out string? table, out bool isArrayElement))
                {
                    string? error = FlushBus();
                    if (error != null)
                    {
                        return new ParseResult(path, ImmutableArray<Bus>.Empty, error);
                    }
                    inBus = isArrayElement && table == BusTable;
                    continue;
                }
                if (!inBus)
                {
                    continue;
                }
                if (GeneratorToml.TryReadStringAssignment(trimmed, "name", out string? parsedName))
                {
                    name = parsedName;
                }
                else if (GeneratorToml.TryReadIntegerAssignment(trimmed, "id", out long parsedId))
                {
                    id = parsedId;
                }
            }

            string? flushError = FlushBus();
            if (flushError != null)
            {
                return new ParseResult(path, ImmutableArray<Bus>.Empty, flushError);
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

            // A project without a bus graph has no bus IDs to name. Emitting an
            // empty class would put a type in the user's namespace that says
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
                string documented = EscapeXml(bus.Name);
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

        private static string EscapeXml(string value) =>
            value.Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;");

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
