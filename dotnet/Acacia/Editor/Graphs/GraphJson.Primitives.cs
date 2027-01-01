using System.Numerics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Graphs;

internal static partial class GraphJson
{
    private abstract class UuidStructConverter<T> : JsonConverter<T>
        where T : struct
    {
        protected abstract T FromGuid(Guid value);
        protected abstract Guid ToGuid(T value);

        public override T Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType != JsonTokenType.String)
            {
                throw new JsonException($"Expected UUID string for {typeof(T).Name}.");
            }

            var text = reader.GetString() ?? throw new JsonException($"Null UUID string for {typeof(T).Name}.");
            return FromGuid(Guid.Parse(text));
        }

        public override void Write(Utf8JsonWriter writer, T value, JsonSerializerOptions options) =>
            writer.WriteStringValue(ToGuid(value).ToString("D"));

        public override T ReadAsPropertyName(
            ref Utf8JsonReader reader,
            Type typeToConvert,
            JsonSerializerOptions options
        )
        {
            var text = reader.GetString() ?? throw new JsonException($"Null UUID key for {typeof(T).Name}.");
            return FromGuid(Guid.Parse(text));
        }

        public override void WriteAsPropertyName(Utf8JsonWriter writer, T value, JsonSerializerOptions options) =>
            writer.WritePropertyName(ToGuid(value).ToString("D"));
    }

    private sealed class GraphIdConverter : UuidStructConverter<GraphId>
    {
        protected override GraphId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphId value) => value.Value;
    }

    private sealed class GraphNodeIdConverter : UuidStructConverter<GraphNodeId>
    {
        protected override GraphNodeId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphNodeId value) => value.Value;
    }

    private sealed class NodeIdConverter : UuidStructConverter<NodeId>
    {
        protected override NodeId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(NodeId value) => value.Value;
    }

    private sealed class GraphPortIdConverter : UuidStructConverter<GraphPortId>
    {
        protected override GraphPortId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphPortId value) => value.Value;
    }

    private sealed class GraphEdgeIdConverter : UuidStructConverter<GraphEdgeId>
    {
        protected override GraphEdgeId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphEdgeId value) => value.Value;
    }

    private sealed class GraphVariableIdConverter : UuidStructConverter<GraphVariableId>
    {
        protected override GraphVariableId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphVariableId value) => value.Value;
    }

    private sealed class GraphGroupIdConverter : UuidStructConverter<GraphGroupId>
    {
        protected override GraphGroupId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphGroupId value) => value.Value;
    }

    private sealed class GraphNoteIdConverter : UuidStructConverter<GraphNoteId>
    {
        protected override GraphNoteId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphNoteId value) => value.Value;
    }

    private sealed class GraphTransactionIdConverter : UuidStructConverter<GraphTransactionId>
    {
        protected override GraphTransactionId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphTransactionId value) => value.Value;
    }

    private sealed class GraphSessionIdConverter : UuidStructConverter<GraphSessionId>
    {
        protected override GraphSessionId FromGuid(Guid value) => new(value);

        protected override Guid ToGuid(GraphSessionId value) => value.Value;
    }

    private sealed class AssetIdConverter : JsonConverter<AssetId>
    {
        public override AssetId Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType != JsonTokenType.String)
            {
                throw new JsonException("Expected string for AssetId.");
            }

            return AssetId.Parse(reader.GetString() ?? string.Empty);
        }

        public override void Write(Utf8JsonWriter writer, AssetId value, JsonSerializerOptions options) =>
            writer.WriteStringValue(value.ToString());
    }

    private sealed class Vector2Converter : JsonConverter<Vector2>
    {
        public override Vector2 Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType != JsonTokenType.StartArray)
            {
                throw new JsonException("Expected 2-element array for Vector2.");
            }

            if (!reader.Read())
            {
                throw new JsonException("Unexpected end of Vector2.");
            }

            var x = reader.GetSingle();
            if (!reader.Read())
            {
                throw new JsonException("Unexpected end of Vector2.");
            }

            var y = reader.GetSingle();
            if (!reader.Read() || reader.TokenType != JsonTokenType.EndArray)
            {
                throw new JsonException("Expected end of Vector2 array.");
            }

            return new Vector2(x, y);
        }

        public override void Write(Utf8JsonWriter writer, Vector2 value, JsonSerializerOptions options)
        {
            writer.WriteStartArray();
            writer.WriteNumberValue(value.X);
            writer.WriteNumberValue(value.Y);
            writer.WriteEndArray();
        }
    }

    private sealed class ColorConverter : JsonConverter<Color>
    {
        public override Color Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType != JsonTokenType.StartArray)
            {
                throw new JsonException("Expected 4-element array for Color.");
            }

            var values = new float[4];
            for (var i = 0; i < 4; i++)
            {
                if (!reader.Read())
                {
                    throw new JsonException("Unexpected end of Color.");
                }

                values[i] = reader.GetSingle();
            }

            if (!reader.Read() || reader.TokenType != JsonTokenType.EndArray)
            {
                throw new JsonException("Expected end of Color array.");
            }

            return new Color(values[0], values[1], values[2], values[3]);
        }

        public override void Write(Utf8JsonWriter writer, Color value, JsonSerializerOptions options)
        {
            writer.WriteStartArray();
            writer.WriteNumberValue(value.R);
            writer.WriteNumberValue(value.G);
            writer.WriteNumberValue(value.B);
            writer.WriteNumberValue(value.A);
            writer.WriteEndArray();
        }
    }

    private sealed class RectConverter : JsonConverter<Rect>
    {
        public override Rect Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType != JsonTokenType.StartArray)
            {
                throw new JsonException("Expected 4-element array for Rect.");
            }

            var values = new float[4];
            for (var i = 0; i < 4; i++)
            {
                if (!reader.Read())
                {
                    throw new JsonException("Unexpected end of Rect.");
                }

                values[i] = reader.GetSingle();
            }

            if (!reader.Read() || reader.TokenType != JsonTokenType.EndArray)
            {
                throw new JsonException("Expected end of Rect array.");
            }

            return new Rect(values[0], values[1], values[2], values[3]);
        }

        public override void Write(Utf8JsonWriter writer, Rect value, JsonSerializerOptions options)
        {
            writer.WriteStartArray();
            writer.WriteNumberValue(value.X);
            writer.WriteNumberValue(value.Y);
            writer.WriteNumberValue(value.Width);
            writer.WriteNumberValue(value.Height);
            writer.WriteEndArray();
        }
    }

    private sealed class ByteArrayIntListConverter : JsonConverter<byte[]>
    {
        public override byte[] Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType == JsonTokenType.String)
            {
                return Convert.FromBase64String(reader.GetString() ?? string.Empty);
            }

            if (reader.TokenType != JsonTokenType.StartArray)
            {
                throw new JsonException("Expected integer array for byte[].");
            }

            var bytes = new List<byte>();
            while (reader.Read())
            {
                if (reader.TokenType == JsonTokenType.EndArray)
                {
                    return bytes.ToArray();
                }

                bytes.Add(reader.GetByte());
            }

            throw new JsonException("Unexpected end of byte[] array.");
        }

        public override void Write(Utf8JsonWriter writer, byte[] value, JsonSerializerOptions options)
        {
            writer.WriteStartArray();
            for (var i = 0; i < value.Length; i++)
            {
                writer.WriteNumberValue(value[i]);
            }

            writer.WriteEndArray();
        }
    }

    private abstract class BitflagsConverter<T> : JsonConverter<T>
        where T : struct, Enum
    {
        private readonly (string Name, uint Bit)[] _flags;

        protected BitflagsConverter(params (string Name, uint Bit)[] flags)
        {
            _flags = flags;
        }

        public override T Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType == JsonTokenType.Number)
            {
                return (T)Enum.ToObject(typeof(T), reader.GetUInt32());
            }

            if (reader.TokenType != JsonTokenType.String)
            {
                throw new JsonException($"Expected bitflags string or number for {typeof(T).Name}.");
            }

            var raw = reader.GetString() ?? string.Empty;
            if (string.IsNullOrWhiteSpace(raw))
            {
                return default;
            }

            uint bits = 0;
            foreach (var part in raw.Split('|'))
            {
                var token = part.Trim();
                if (token.Length == 0)
                {
                    continue;
                }

                var matched = false;
                foreach (var (name, bit) in _flags)
                {
                    if (string.Equals(name, token, StringComparison.Ordinal))
                    {
                        bits |= bit;
                        matched = true;
                        break;
                    }
                }

                if (!matched)
                {
                    throw new JsonException($"Unknown {typeof(T).Name} flag '{token}'.");
                }
            }

            return (T)Enum.ToObject(typeof(T), bits);
        }

        public override void Write(Utf8JsonWriter writer, T value, JsonSerializerOptions options)
        {
            var bits = Convert.ToUInt32(value);
            if (bits == 0)
            {
                writer.WriteStringValue(string.Empty);
                return;
            }

            var names = new List<string>();
            foreach (var (name, bit) in _flags)
            {
                if ((bits & bit) == bit)
                {
                    names.Add(name);
                }
            }

            writer.WriteStringValue(string.Join(" | ", names));
        }
    }

    private sealed class GraphCapabilitiesConverter : BitflagsConverter<GraphCapabilities>
    {
        public GraphCapabilitiesConverter()
            : base(
                ("VARIABLES", (uint)GraphCapabilities.Variables),
                ("GROUPS", (uint)GraphCapabilities.Groups),
                ("NOTES", (uint)GraphCapabilities.Notes),
                ("NODE_BOUNDARY_EDGES", (uint)GraphCapabilities.NodeBoundaryEdges),
                ("DYNAMIC_PORTS", (uint)GraphCapabilities.DynamicPorts),
                ("SUBGRAPH_INTERFACE", (uint)GraphCapabilities.SubgraphInterface)
            ) { }
    }

    private sealed class NodeCapabilitiesConverter : BitflagsConverter<NodeCapabilities>
    {
        public NodeCapabilitiesConverter()
            : base(
                ("SELECTABLE", (uint)NodeCapabilities.Selectable),
                ("MOVABLE", (uint)NodeCapabilities.Movable),
                ("DELETABLE", (uint)NodeCapabilities.Deletable),
                ("COPYABLE", (uint)NodeCapabilities.Copyable),
                ("DUPLICABLE", (uint)NodeCapabilities.Duplicable),
                ("RESIZABLE", (uint)NodeCapabilities.Resizable),
                ("GROUPABLE", (uint)NodeCapabilities.Groupable),
                ("COLLAPSIBLE", (uint)NodeCapabilities.Collapsible),
                ("RENAMABLE", (uint)NodeCapabilities.Renamable)
            ) { }
    }

    private sealed class PortFlagsConverter : BitflagsConverter<PortFlags>
    {
        public PortFlagsConverter()
            : base(
                ("DYNAMIC", (uint)PortFlags.Dynamic),
                ("OPTIONAL", (uint)PortFlags.Optional),
                ("HIDDEN", (uint)PortFlags.Hidden),
                ("ADVANCED", (uint)PortFlags.Advanced)
            ) { }
    }

    private sealed class SnakeCaseEnumConverter<T> : JsonConverter<T>
        where T : struct, Enum
    {
        private readonly Dictionary<string, T> _byWire;
        private readonly Dictionary<T, string> _toWire;

        public SnakeCaseEnumConverter()
        {
            _byWire = new Dictionary<string, T>(StringComparer.Ordinal);
            _toWire = new Dictionary<T, string>();
            foreach (var value in Enum.GetValues<T>())
            {
                var wire = ToSerdeSnakeCase(value.ToString());
                _byWire[wire] = value;
                _toWire[value] = wire;
            }
        }

        public override T Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        {
            if (reader.TokenType != JsonTokenType.String)
            {
                throw new JsonException($"Expected string for {typeof(T).Name}.");
            }

            var wire = reader.GetString() ?? string.Empty;
            if (_byWire.TryGetValue(wire, out var value))
            {
                return value;
            }

            throw new JsonException($"Unknown {typeof(T).Name} value '{wire}'.");
        }

        public override void Write(Utf8JsonWriter writer, T value, JsonSerializerOptions options) =>
            writer.WriteStringValue(_toWire[value]);

        // Matches serde's `rename_all = "snake_case"` exactly (e.g. `Texture2D` -> `texture2_d`).
        private static string ToSerdeSnakeCase(string name)
        {
            var sb = new StringBuilder(name.Length + 4);
            for (var i = 0; i < name.Length; i++)
            {
                var ch = name[i];
                if (i > 0 && char.IsUpper(ch))
                {
                    sb.Append('_');
                }

                sb.Append(char.ToLowerInvariant(ch));
            }

            return sb.ToString();
        }
    }
}
