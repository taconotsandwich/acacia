//! A `tracing` subscriber layer that forwards span timings into the profiler's
//! scope system. When a tracing span opens, `begin()` is called; when it
//! closes, `end()` is called. This allows any code instrumented with
//! `tracing::info_span!` or `#[instrument]` to appear in the profiler timeline
//! without depending on `acacia-profiler` directly.

use std::fmt;

use tracing::span;
use tracing_subscriber::layer;
use tracing_subscriber::registry::LookupSpan;

/// A `tracing_subscriber::Layer` that bridges tracing spans into the profiler.
pub struct ProfilerTracingLayer;

impl<S> layer::Layer<S> for ProfilerTracingLayer
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: layer::Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            let name = format!("{}", DisplayAttrs(attrs));
            span.extensions_mut().insert(SpanName(name));
        }
    }

    fn on_enter(&self, id: &span::Id, ctx: layer::Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            let exts = span.extensions();
            if let Some(name) = exts.get::<SpanName>() {
                crate::scope::begin(&name.0);
            }
        }
    }

    fn on_exit(&self, _id: &span::Id, _ctx: layer::Context<'_, S>) {
        crate::scope::end();
    }
}

/// Stores the formatted span name in span extensions.
struct SpanName(String);

/// Helper to format span attributes into a display name.
struct DisplayAttrs<'a>(&'a span::Attributes<'a>);

impl<'a> fmt::Display for DisplayAttrs<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.metadata().name())
    }
}
