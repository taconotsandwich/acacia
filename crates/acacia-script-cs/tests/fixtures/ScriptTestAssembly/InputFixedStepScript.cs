using Acacia.Engine;
using Acacia.Engine.Input;

namespace ScriptTestAssembly;

/// <summary>Counts <c>Gameplay</c> fixed steps against fixed updates, to place the FixedStep event in each step.</summary>
public partial class InputFixedStepScript : AcaciaScript, IAwake, IFixedUpdate
{
    public int StepCount;
    public int FixedUpdateCount;
    public int OutOfOrder;
    public int JumpPresses;
    public int LastTick;
    private long _stepTick = -1;

    public void Awake() => JumpControls.For(Input.PrimaryUser).Gameplay.FixedStep += OnFixedStep;

    private void OnFixedStep(in JumpControls.GameplayFrame frame)
    {
        // One FixedStep per step.
        if (frame.Tick == _stepTick)
            OutOfOrder++;
        StepCount++;
        JumpPresses += frame.Jump.PressCount;
        _stepTick = frame.Tick;
        LastTick = (int)frame.Tick;
    }

    public void FixedUpdate()
    {
        // This step's FixedStep ran before its fixed update.
        if (_stepTick != (long)Time.FixedTickCount)
            OutOfOrder++;
        FixedUpdateCount++;
    }
}
