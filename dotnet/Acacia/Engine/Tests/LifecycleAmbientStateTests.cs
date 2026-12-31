using Xunit;

namespace Acacia.Engine.Tests;

public sealed class LifecycleAmbientStateTests
{
    [Fact]
    public void LifecycleAmbientStateIsIsolatedPerWorkerThread()
    {
        float originalDelta = Time.DeltaTime;
        float originalFixedDelta = Time.FixedDeltaTime;
        try
        {
            Time.DeltaTime = 0.25f;
            Time.FixedDeltaTime = 0.5f;

            float workerInitialDelta = -1f;
            float workerInitialFixedDelta = -1f;
            Exception? workerFailure = null;
            var worker = new Thread(() =>
            {
                try
                {
                    workerInitialDelta = Time.DeltaTime;
                    workerInitialFixedDelta = Time.FixedDeltaTime;
                    Time.DeltaTime = 9f;
                    Time.FixedDeltaTime = 1f / 30f;
                }
                catch (Exception error)
                {
                    workerFailure = error;
                }
            });
            worker.Start();
            worker.Join();

            Assert.Null(workerFailure);
            Assert.Equal(0f, workerInitialDelta);
            Assert.Equal(1f / 60f, workerInitialFixedDelta);
            Assert.Equal(0.25f, Time.DeltaTime);
            Assert.Equal(0.5f, Time.FixedDeltaTime);
        }
        finally
        {
            Time.DeltaTime = originalDelta;
            Time.FixedDeltaTime = originalFixedDelta;
        }
    }
}
