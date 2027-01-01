namespace Acacia.Engine.Physics2D;

/// <summary>Controls what steps the 2D physics simulation.</summary>
public enum SimulationMode : byte
{
    /// <summary>The engine steps the simulation on every fixed update.</summary>
    FixedUpdate = 0,

    /// <summary>The game steps the simulation itself.</summary>
    Script = 1,
}
