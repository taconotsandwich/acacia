using System;

namespace Acacia.Shared
{
    internal static class ScriptDimensionContract
    {
        internal static string DescriptorDimension(string scriptDimension) =>
            scriptDimension switch
            {
                "general" => "any",
                "2d" => "requires2D",
                "3d" => "requires3D",
                _ => throw new ArgumentException("Unknown script dimension: " + scriptDimension),
            };
    }
}
