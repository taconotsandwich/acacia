use crate::{RecordedAnalyzerBlock, RecordedAnalyzerEvent, RecordedClipWrite, RecordedFileWrite};
use std::{any::Any, fmt};

pub trait AnalyzerTrace: fmt::Debug + Send {
    fn id(&self) -> u64;

    fn replaying(&self) -> bool;

    fn next(&self) -> Option<RecordedAnalyzerEvent>;

    fn record(&self, event: RecordedAnalyzerEvent);

    fn fail(&self);
}

pub trait AnalyzerRecordingState: fmt::Debug + Send {
    fn as_any(&self) -> &dyn Any;

    fn as_any_mut(&mut self) -> &mut dyn Any;

    fn identity(&self) -> Option<u64>;

    fn processed(&self) -> bool;

    fn replace_trace(
        &mut self,
        trace: Option<Box<dyn AnalyzerTrace>>,
    ) -> Option<Box<dyn AnalyzerTrace>>;
}

/// Capture support retained beside a built-in analyzer's processing state.
#[derive(Debug)]
pub struct AnalyzerRecording<D> {
    definition: D,
    processed: bool,
    trace: Option<Box<dyn AnalyzerTrace>>,
}

impl<D> AnalyzerRecording<D> {
    pub fn new(definition: D) -> Self {
        Self {
            definition,
            processed: false,
            trace: None,
        }
    }

    pub fn definition(&self) -> &D {
        &self.definition
    }

    pub fn processed(&self) -> bool {
        self.processed
    }

    pub fn observe(
        &mut self,
        samples: usize,
        channels: usize,
        sample_rate: u32,
        dsp_sample: u64,
        reset: bool,
    ) -> bool {
        self.processed = true;
        let Some(trace) = &self.trace else {
            return reset;
        };
        let block = RecordedAnalyzerBlock {
            samples,
            channels,
            sample_rate,
            dsp_sample,
            reset,
        };
        if trace.replaying() {
            if let Some(RecordedAnalyzerEvent::Block(expected)) = trace.next()
                && expected
                    == (RecordedAnalyzerBlock {
                        reset: expected.reset,
                        ..block
                    })
            {
                return expected.reset;
            }
            trace.fail();
            return false;
        }
        trace.record(RecordedAnalyzerEvent::Block(block));
        reset
    }

    pub fn onset(
        &mut self,
        dsp_sample: u64,
        strength: f32,
        sample_rate: u32,
        send: impl FnOnce() -> bool,
    ) -> bool {
        self.processed = true;
        let Some(trace) = &self.trace else {
            return send();
        };
        let observation = |accepted| RecordedAnalyzerEvent::Onset {
            dsp_sample,
            strength_bits: strength.to_bits(),
            sample_rate,
            accepted,
        };
        if trace.replaying() {
            if let Some(expected @ RecordedAnalyzerEvent::Onset { accepted, .. }) = trace.next()
                && expected == observation(accepted)
            {
                if !accepted {
                    return false;
                }
                if send() {
                    return true;
                }
            }
            trace.fail();
            return false;
        }
        let accepted = send();
        trace.record(observation(accepted));
        accepted
    }

    pub fn used(&mut self) {
        self.processed = true;
    }

    pub fn clip_write(
        &mut self,
        write: impl FnOnce(Option<RecordedClipWrite>) -> RecordedClipWrite,
    ) {
        self.write_observation(|expected| {
            RecordedAnalyzerEvent::ClipWrite(write(match expected {
                Some(RecordedAnalyzerEvent::ClipWrite(write)) => Some(write),
                _ => None,
            }))
        });
    }

    pub fn file_write(
        &mut self,
        write: impl FnOnce(Option<RecordedFileWrite>) -> RecordedFileWrite,
    ) {
        self.write_observation(|expected| {
            RecordedAnalyzerEvent::FileWrite(write(match expected {
                Some(RecordedAnalyzerEvent::FileWrite(write)) => Some(write),
                _ => None,
            }))
        });
    }

    pub fn replaying(&self) -> bool {
        self.trace.as_ref().is_some_and(|trace| trace.replaying())
    }

    pub fn pcm_state(&mut self, native: (bool, bool)) -> (bool, bool) {
        self.processed = true;
        let Some(trace) = &self.trace else {
            return native;
        };
        if trace.replaying() {
            if let Some(RecordedAnalyzerEvent::PcmState { closed, finished }) = trace.next()
                && (!native.0 || closed)
                && (!native.1 || finished)
            {
                return (closed, finished);
            }
            trace.fail();
            return (true, true);
        }
        trace.record(RecordedAnalyzerEvent::PcmState {
            closed: native.0,
            finished: native.1,
        });
        native
    }

    pub fn pcm_write(&mut self, frames: usize, native: usize) -> usize {
        self.processed = true;
        let Some(trace) = &self.trace else {
            return native;
        };
        if trace.replaying() {
            if let Some(RecordedAnalyzerEvent::PcmWrite {
                frames: expected,
                accepted,
            }) = trace.next()
                && expected == frames
                && accepted <= native
            {
                return accepted;
            }
            trace.fail();
            return 0;
        }
        trace.record(RecordedAnalyzerEvent::PcmWrite {
            frames,
            accepted: native,
        });
        native
    }

    pub fn replace_trace(
        &mut self,
        trace: Option<Box<dyn AnalyzerTrace>>,
    ) -> Option<Box<dyn AnalyzerTrace>> {
        std::mem::replace(&mut self.trace, trace)
    }

    pub fn identity(&self) -> Option<u64> {
        self.trace.as_ref().map(|trace| trace.id())
    }

    fn write_observation(
        &mut self,
        write: impl FnOnce(Option<RecordedAnalyzerEvent>) -> RecordedAnalyzerEvent,
    ) {
        self.processed = true;
        let Some(trace) = &self.trace else {
            write(None);
            return;
        };
        if trace.replaying() {
            if let Some(expected) = trace.next()
                && write(Some(expected)) == expected
            {
                return;
            }
            trace.fail();
            return;
        }
        trace.record(write(None));
    }
}

impl<D> AnalyzerRecordingState for AnalyzerRecording<D>
where
    D: Any + fmt::Debug + Send,
{
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn identity(&self) -> Option<u64> {
        AnalyzerRecording::identity(self)
    }

    fn processed(&self) -> bool {
        AnalyzerRecording::processed(self)
    }

    fn replace_trace(
        &mut self,
        trace: Option<Box<dyn AnalyzerTrace>>,
    ) -> Option<Box<dyn AnalyzerTrace>> {
        AnalyzerRecording::replace_trace(self, trace)
    }
}
