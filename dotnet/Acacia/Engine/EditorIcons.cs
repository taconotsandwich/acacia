#nullable enable

#if !NET6_0_OR_GREATER
using System;
using System.Collections.Generic;
#endif

#if ACACIA_EDITOR_ICONS_TOOLING && !ACACIA_ENGINE_PACKAGE_FILTERED
namespace Acacia.Tooling
#else
namespace Acacia.Engine
#endif
{
#if ACACIA_EDITOR_ICONS_TOOLING && !ACACIA_ENGINE_PACKAGE_FILTERED
    internal static class EditorIcons
#else
    public static class EditorIcons
#endif
    {
        public const string Camera = "editor:camera";
        public const string Photo = "editor:photo";
        public const string Cube = "editor:cube";
        public const string CircleStack = "editor:circle-stack";
        public const string LightBulb = "editor:light-bulb";
        public const string Sun = "editor:sun";
        public const string Moon = "editor:moon";
        public const string MusicalNote = "editor:musical-note";
        public const string SpeakerWave = "editor:speaker-wave";
        public const string Film = "editor:film";
        public const string Sparkles = "editor:sparkles";
        public const string Map = "editor:map";
        public const string MapPin = "editor:map-pin";
        public const string Flag = "editor:flag";
        public const string RectangleGroup = "editor:rectangle-group";
        public const string Squares2x2 = "editor:squares-2x2";
        public const string Square2Stack = "editor:square-2-stack";
        public const string ArrowsPointingOut = "editor:arrows-pointing-out";
        public const string Identification = "editor:identification";
        public const string ShieldCheck = "editor:shield-check";
        public const string Tag = "editor:tag";
        public const string Swatch = "editor:swatch";
        public const string Document = "editor:document";
        public const string DocumentText = "editor:document-text";
        public const string Script = "editor:code-bracket";
        public const string NoSymbol = "editor:no-symbol";
        public const string BarsArrowDown = "editor:bars-arrow-down";
        public const string AdjustmentsHorizontal = "editor:adjustments-horizontal";
        public const string Share = "editor:share";
        public const string Signal = "editor:signal";
        public const string PencilSquare = "editor:pencil-square";
        public const string Link = "editor:link";

        public static IReadOnlyList<string> All { get; } =
            Array.AsReadOnly(
                new[]
                {
                    Camera,
                    Photo,
                    Cube,
                    CircleStack,
                    LightBulb,
                    Sun,
                    Moon,
                    MusicalNote,
                    SpeakerWave,
                    Film,
                    Sparkles,
                    Map,
                    MapPin,
                    Flag,
                    RectangleGroup,
                    Squares2x2,
                    Square2Stack,
                    ArrowsPointingOut,
                    Identification,
                    ShieldCheck,
                    Tag,
                    Swatch,
                    Document,
                    DocumentText,
                    Script,
                    NoSymbol,
                    BarsArrowDown,
                    AdjustmentsHorizontal,
                    Share,
                    Signal,
                    PencilSquare,
                    Link,
                }
            );

        public static string? Name(string icon)
        {
            return icon switch
            {
                Camera => "camera",
                Photo => "photo",
                Cube => "cube",
                CircleStack => "circle-stack",
                LightBulb => "light-bulb",
                Sun => "sun",
                Moon => "moon",
                MusicalNote => "musical-note",
                SpeakerWave => "speaker-wave",
                Film => "film",
                Sparkles => "sparkles",
                Map => "map",
                MapPin => "map-pin",
                Flag => "flag",
                RectangleGroup => "rectangle-group",
                Squares2x2 => "squares-2x2",
                Square2Stack => "square-2-stack",
                ArrowsPointingOut => "arrows-pointing-out",
                Identification => "identification",
                ShieldCheck => "shield-check",
                Tag => "tag",
                Swatch => "swatch",
                Document => "document",
                DocumentText => "document-text",
                Script => "code-bracket",
                NoSymbol => "no-symbol",
                BarsArrowDown => "bars-arrow-down",
                AdjustmentsHorizontal => "adjustments-horizontal",
                Share => "share",
                Signal => "signal",
                PencilSquare => "pencil-square",
                Link => "link",
                _ => null,
            };
        }
    }
}
