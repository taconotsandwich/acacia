use super::*;

use crate::source_graph::runtime::GraphRenderer;
use crate::source_graph::runtime::clip::{GraphClip, GraphClipSource};
use serde::{Serializer, ser::SerializeMap, ser::SerializeSeq};
use std::collections::BTreeMap;
test_access! {

pub(in crate::command_capture) struct BorrowedClips<'a> {
    clips: &'a BTreeMap<String, Arc<AudioClip>>,
    pub(in crate::command_capture) include_pcm: bool,
}
}

impl<'a> BorrowedClips<'a> {
    pub(in crate::command_capture) fn new(clips: &'a BTreeMap<String, Arc<AudioClip>>) -> Self {
        Self {
            clips,
            include_pcm: true,
        }
    }
}

impl Serialize for BorrowedClips<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.clips.len()))?;
        for (name, clip) in self.clips {
            let mut recorded = RecordedGraphClip::capture(clip);
            if !self.include_pcm
                && let RecordedGraphAsset::Buffer { samples } = &mut recorded.data
            {
                *samples = &[];
            }
            map.serialize_entry(name, &recorded)?;
        }
        map.end()
    }
}
test_access! {

pub(in crate::command_capture) struct BorrowedClipNodes<'a> {
    renderer: &'a GraphRenderer,
    history: bool,
    count: usize,
    pub(in crate::command_capture) include_pcm: bool,
}
}

impl<'a> BorrowedClipNodes<'a> {
    pub(in crate::command_capture) fn new(
        renderer: &'a GraphRenderer,
        history: bool,
    ) -> Option<Self> {
        let mut result = Self {
            renderer,
            history,
            count: 0,
            include_pcm: true,
        };
        for (id, clip) in renderer.recording_clips() {
            result.count += usize::from(result.capture(id, clip)?.is_some());
        }
        Some(result)
    }
    test_access! {

        fn capture(
            &self,
            id: u32,
            clip: &'a dyn GraphClip,
        ) -> Option<Option<RecordedGraphClipSource<&'a [f32]>>> {
            let definition = self
                .renderer
                .program
                .definition
                .nodes
                .iter()
                .find(|node| node.id == id)?;
            let crate::SourceGraphNodeKind::Clip { clip: name, .. } = &definition.kind else {
                return None;
            };
            if !matches!(
                self.renderer.program.clips[name].data,
                AudioClipData::Streaming { .. }
            ) {
                return Some(None);
            }
            Some(Some(match clip.source() {
                GraphClipSource::Buffer(samples) => RecordedGraphClipSource::Buffer {
                    samples: if self.include_pcm { samples } else { &[] },
                },
                GraphClipSource::Stream(stream) => RecordedGraphClipSource::Stream {
                    stream: if self.history {
                        stream.recorded_stream()?
                    } else {
                        stream.recorded_initial_stream()?
                    },
                },
                GraphClipSource::Unsupported => return None,
            }))
        }
    }
}

impl Serialize for BorrowedClipNodes<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.count))?;
        for (id, clip) in self.renderer.recording_clips() {
            if let Some(source) = self
                .capture(id, clip)
                .ok_or_else(|| serde::ser::Error::custom("graph source cannot be captured"))?
            {
                sequence.serialize_element(&(id, source))?;
            }
        }
        sequence.end()
    }
}
