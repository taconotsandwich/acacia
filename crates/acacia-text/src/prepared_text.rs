use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Text handed to the shaper together with the mapping back to the source it
/// was prepared from.
///
/// Preparation rewrites authored text before it is shaped, so a prepared byte
/// offset is not a source byte offset: white space collapses, and later
/// preparation stages change length in both directions. Everything that
/// reports a position back to authoring -- selection, caret, inline fragment
/// bounds, missing-glyph diagnostics -- needs the source offset, so the
/// mapping travels with the prepared text instead of being guessed from the
/// two strings after the fact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreparedText {
    source: String,
    prepared: String,
    runs: Vec<PreparedRun>,
}

/// One contiguous piece of prepared text and the source bytes it stands for.
///
/// Runs cover the prepared text end to end and advance through the source, so
/// a lookup in either direction is a single search. A `verbatim` run kept its
/// source bytes and maps byte for byte. Any other run maps as a unit: prepared
/// graphemes inside it land on source grapheme boundaries, which is what makes
/// a collapsed white-space run, a length-changing transform, and text inserted
/// during preparation all resolve to a defined source position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRun {
    pub prepared: Range<usize>,
    pub source: Range<usize>,
    /// The run's prepared bytes are its source bytes, so offsets inside it map
    /// by arithmetic rather than by grapheme.
    pub verbatim: bool,
}

impl PreparedText {
    /// Prepared text that is its source: the mapping is the identity. Used by
    /// paths that shape authored text as written.
    pub fn verbatim(source: &str) -> Self {
        let runs = if source.is_empty() {
            Vec::new()
        } else {
            vec![PreparedRun {
                prepared: 0..source.len(),
                source: 0..source.len(),
                verbatim: true,
            }]
        };
        Self {
            source: source.to_owned(),
            prepared: source.to_owned(),
            runs,
        }
    }

    /// The authored text this was prepared from.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The prepared text the shaper sees.
    pub fn as_str(&self) -> &str {
        &self.prepared
    }

    /// Whether preparation produced no shapeable text.
    pub fn is_empty(&self) -> bool {
        self.prepared.is_empty()
    }

    pub fn runs(&self) -> &[PreparedRun] {
        &self.runs
    }

    /// The source byte offset a prepared byte offset stands for.
    pub fn source_offset(&self, prepared: usize) -> usize {
        let prepared = prepared.min(self.prepared.len());
        let index = self.runs.partition_point(|run| run.prepared.end <= prepared);
        let Some(run) = self.runs.get(index) else {
            // Past the last run: the end of the prepared text maps to the end
            // of the source it consumed.
            return self.runs.last().map_or(0, |run| run.source.end);
        };
        if prepared <= run.prepared.start {
            return run.source.start;
        }
        if run.verbatim {
            return run.source.start + (prepared - run.prepared.start);
        }
        let prepared = floor_boundary(&self.prepared, prepared);
        let graphemes = self.prepared[run.prepared.start..prepared].graphemes(true).count();
        run.source.start + grapheme_boundary(&self.source[run.source.clone()], graphemes)
    }

    /// The source byte range a prepared byte range stands for.
    ///
    /// A range a transform grew inside one source grapheme -- the second `S`
    /// an upper cased sharp s became, say -- has no source bytes of its own to
    /// name. Reporting none would leave a shaped glyph the author can neither
    /// select nor hit test, so such a range widens to the whole grapheme it was
    /// mapped from, which is the smallest thing the source can address.
    pub fn source_range(&self, prepared: Range<usize>) -> Range<usize> {
        let start = self.source_offset(prepared.start);
        let end = self.source_offset(prepared.end).max(start);
        if start < end || prepared.start >= prepared.end {
            return start..end;
        }
        self.enclosing_grapheme(prepared.start, start)
    }

    /// The grapheme at source offset `source` inside the run that prepared
    /// offset `prepared` falls in, or an empty range at `source` when that run
    /// stands for no source bytes at all, which is what text preparation
    /// inserted does.
    fn enclosing_grapheme(&self, prepared: usize, source: usize) -> Range<usize> {
        let index = self.runs.partition_point(|run| run.prepared.end <= prepared);
        let Some(run) = self.runs.get(index).filter(|run| !run.source.is_empty()) else {
            return source..source;
        };
        let mut grapheme = run.source.start..run.source.start;
        for (offset, text) in self.source[run.source.clone()].grapheme_indices(true) {
            grapheme = run.source.start + offset..run.source.start + offset + text.len();
            if grapheme.contains(&source) {
                break;
            }
        }
        grapheme
    }

    /// The prepared byte offset a source byte offset reaches. Source bytes that
    /// preparation dropped snap forward to the next surviving position.
    pub fn prepared_offset(&self, source: usize) -> usize {
        let source = source.min(self.source.len());
        let index = self.runs.partition_point(|run| run.source.end <= source);
        let Some(run) = self.runs.get(index) else {
            return self.prepared.len();
        };
        if source <= run.source.start {
            return run.prepared.start;
        }
        if run.verbatim {
            return run.prepared.start + (source - run.source.start);
        }
        let source = floor_boundary(&self.source, source);
        let graphemes = self.source[run.source.start..source].graphemes(true).count();
        run.prepared.start + grapheme_boundary(&self.prepared[run.prepared.clone()], graphemes)
    }

    /// A subslice covering prepared bytes in `range`, retaining source offsets.
    pub fn slice_prepared(&self, range: Range<usize>) -> Self {
        let start = range.start.min(self.prepared.len());
        let end = range.end.max(start).min(self.prepared.len());
        let mut runs = Vec::new();
        for run in &self.runs {
            let cs = run.prepared.start.max(start);
            let ce = run.prepared.end.min(end);
            if cs >= ce {
                continue;
            }
            let src = if run.verbatim {
                let s = run.source.start + (cs - run.prepared.start);
                s..s + (ce - cs)
            } else {
                let s = self.source_offset(cs);
                let e = self.source_offset(ce).max(s);
                s..e
            };
            runs.push(PreparedRun {
                prepared: (cs - start)..(ce - start),
                source: src,
                verbatim: run.verbatim,
            });
        }
        Self {
            source: self.source.clone(),
            prepared: self.prepared[start..end].to_owned(),
            runs,
        }
    }
}

/// Accumulates prepared text and its source mapping while a preparation stage
/// walks the source.
pub(crate) struct PreparedTextBuilder {
    source: String,
    prepared: String,
    runs: Vec<PreparedRun>,
}

impl PreparedTextBuilder {
    pub(crate) fn new(source: &str) -> Self {
        Self {
            source: source.to_owned(),
            prepared: String::new(),
            runs: Vec::new(),
        }
    }

    /// Emit `text` as the prepared form of the source bytes in `source`.
    ///
    /// A piece that reproduces its source bytes maps byte for byte, and
    /// adjacent such pieces merge into one run, so ordinary text costs a single
    /// run no matter how it was walked.
    pub(crate) fn push(&mut self, source: Range<usize>, text: &str) {
        let start = self.prepared.len();
        self.prepared.push_str(text);
        let run = PreparedRun {
            prepared: start..self.prepared.len(),
            verbatim: self.source.get(source.clone()) == Some(text),
            source,
        };
        match self.runs.last_mut() {
            Some(last) if last.verbatim && run.verbatim && last.source.end == run.source.start => {
                last.prepared.end = run.prepared.end;
                last.source.end = run.source.end;
            }
            _ => self.runs.push(run),
        }
    }

    pub(crate) fn finish(self) -> PreparedText {
        PreparedText {
            source: self.source,
            prepared: self.prepared,
            runs: self.runs,
        }
    }
}

/// The greatest character boundary of `text` at or below `index`. Callers hand
/// in byte offsets they hold for their own reasons, so a run that maps by
/// grapheme rounds down to a sliceable position rather than panicking.
fn floor_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// Byte offset of the `index`th grapheme boundary in `text`, clamped to its
/// end. Boundary `0` is the start and the last boundary is `text.len()`.
fn grapheme_boundary(text: &str, index: usize) -> usize {
    text.grapheme_indices(true)
        .map(|(offset, _)| offset)
        .chain(std::iter::once(text.len()))
        .nth(index)
        .unwrap_or(text.len())
}

#[cfg(test)]
#[path = "tests/prepared_text/mod.rs"]
mod tests;
