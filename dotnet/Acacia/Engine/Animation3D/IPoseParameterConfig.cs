#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

/// <summary>What every parameter task's configuration has in common.</summary>
public interface IPoseParameterConfig
{
    /// <summary>Gets the parameter's name, as the target's graph declares it.</summary>
    string Parameter { get; }

    /// <summary>Gets the animator to write to.</summary>
    AnimatorTarget Target { get; }
}
