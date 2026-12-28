//! Optional diagnostic markers. The normal renderer specialises on the
//! empty tracer and requires neither GPU queries nor runtime feature checks.
use super::{Drawing, Gpu, Studio};
use std::io;
use wgpu::{CommandEncoder, Features, QuerySet, QueryType, RenderPass, TextureView};

/// GPU interval ending at a timestamp in [Studio::encode_profiled].
/// A stage can appear several times in one frame or be absent on a cache hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuPhase {
    /// Initial marker, with no preceding interval.
    Start,
    /// Rebuild the wallpaper.
    Background,
    /// Generate the frost mip levels needed by one layer.
    Blur,
    /// Copy the source underneath the glass or commit an inner tile.
    Copy,
    /// Composite the glass contours.
    Glass,
    /// Draw flat shapes and text, including render pass completion.
    Ink,
    /// Copy, glass and ink together on hardware without in-pass timestamps.
    Composite,
}

pub(super) trait Trace {
    fn mark(&mut self, _encoder: &mut CommandEncoder, _phase: GpuPhase) {}
    fn in_pass(&mut self, _pass: &mut RenderPass<'_>, _phase: GpuPhase) {}
}

impl Trace for () {}

struct Markers<'a> {
    queries: &'a QuerySet,
    next: u32,
    split: bool,
    phases: Vec<(GpuPhase, bool)>,
}

impl Trace for Markers<'_> {
    fn mark(&mut self, encoder: &mut CommandEncoder, phase: GpuPhase) {
        encoder.write_timestamp(self.queries, self.next);
        self.next += 1;
        self.phases.push((
            if !self.split && matches!(phase, GpuPhase::Ink | GpuPhase::Copy) {
                GpuPhase::Composite
            } else {
                phase
            },
            false,
        ));
    }

    fn in_pass(&mut self, pass: &mut RenderPass<'_>, phase: GpuPhase) {
        if self.split {
            pass.write_timestamp(self.queries, self.next);
            self.next += 1;
            self.phases.push((phase, true));
        }
    }
}

impl Studio {
    /// Like [Self::encode], with sequential timestamps into a caller-owned
    /// timestamp query set. Reserve at least 2 + 5 × (2 + extra layers)
    /// slots starting at `first`. Only the returned markers are written.
    /// The caller resolves the queries, submits and reads the ticks.
    /// Adjacent tick differences include instrumentation and pass overhead.
    /// Keep a separate uninstrumented run for overall performance comparisons.
    pub fn encode_profiled(
        &mut self,
        gpu: &Gpu,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        frame: &Drawing,
        queries: &QuerySet,
        first: u32,
    ) -> io::Result<Vec<GpuPhase>> {
        let marks = self.encode_profiled_scoped(gpu, encoder, target, frame, queries, first)?;
        Ok(marks.into_iter().map(|(phase, _)| phase).collect())
    }

    /// Like [Self::encode_profiled], keeping each timestamp's scope. The
    /// second value is true when the marker was issued inside a render pass.
    /// A [GpuPhase::Copy] inside a pass measures the backdrop draw. Outside
    /// a pass it includes the tile transfer and preceding pass completion.
    /// Without in-pass timestamps both are part of [GpuPhase::Composite].
    /// This uses the same queries and ordering as [Self::encode_profiled].
    pub fn encode_profiled_scoped(
        &mut self,
        gpu: &Gpu,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        frame: &Drawing,
        queries: &QuerySet,
        first: u32,
    ) -> io::Result<Vec<(GpuPhase, bool)>> {
        let features = gpu.device.features();
        if !features.contains(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "GPU encoder timestamps unavailable",
            ));
        }
        let split = features.contains(Features::TIMESTAMP_QUERY_INSIDE_PASSES);
        // A middle layer can issue a separate copy after drawing the tile,
        // including on devices that cannot timestamp a render pass.
        let capacity = 2 + (frame.layers.len() + 2) * if split { 5 } else { 3 };
        if !matches!(queries.ty(), QueryType::Timestamp)
            || (queries.count().saturating_sub(first) as usize) < capacity
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Insufficient timestamp query slots",
            ));
        }
        let mut trace = Markers {
            queries,
            next: first,
            split,
            phases: Vec::with_capacity(capacity),
        };
        trace.mark(encoder, GpuPhase::Start);
        self.encode_traced(gpu, encoder, target, frame, &mut trace);
        Ok(trace.phases)
    }
}
