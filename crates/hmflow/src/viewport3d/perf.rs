//! Métricas de rendimiento con caché caliente del visor 3D (órbita y árbol).

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const WINDOW: usize = 120;

/// Registro ligero de tiempos por cuadro, latencia de árbol y cargas de buffers GPU.
pub(crate) struct PerfMonitor {
    orbit_ms: VecDeque<f32>,
    tree_latency_ms: VecDeque<f32>,
    pending_tree_click: Option<Instant>,
    last_orbit_frame: Option<Instant>,
    pub gpu_uploads: Arc<AtomicU64>,
    pub visible: bool,
}

impl Default for PerfMonitor {
    fn default() -> Self {
        Self {
            orbit_ms: VecDeque::with_capacity(WINDOW),
            tree_latency_ms: VecDeque::with_capacity(WINDOW),
            pending_tree_click: None,
            last_orbit_frame: None,
            gpu_uploads: Arc::new(AtomicU64::new(0)),
            visible: false,
        }
    }
}

impl PerfMonitor {
    /// Marca el instante en que el usuario pulsó un control del árbol o modo de vista.
    pub(crate) fn mark_tree_action(&mut self) {
        self.pending_tree_click = Some(Instant::now());
    }

    /// Registra la presentación del primer cuadro tras un clic en el árbol.
    pub(crate) fn finish_frame(&mut self, orbiting: bool) {
        let now = Instant::now();
        if let Some(started) = self.pending_tree_click.take() {
            let ms = started.elapsed().as_secs_f32() * 1000.0;
            push_ring(&mut self.tree_latency_ms, ms);
        }
        if orbiting {
            if let Some(prev) = self.last_orbit_frame {
                let dt = now.duration_since(prev).as_secs_f32() * 1000.0;
                if dt < 250.0 {
                    push_ring(&mut self.orbit_ms, dt);
                }
            }
            self.last_orbit_frame = Some(now);
        } else {
            self.last_orbit_frame = None;
        }
    }

    pub(crate) fn orbit_p95_ms(&self) -> Option<f32> {
        percentile(&self.orbit_ms, 0.95)
    }

    pub(crate) fn tree_p95_ms(&self) -> Option<f32> {
        percentile(&self.tree_latency_ms, 0.95)
    }

    pub(crate) fn uploads(&self) -> u64 {
        self.gpu_uploads.load(Ordering::Relaxed)
    }
}

fn push_ring(ring: &mut VecDeque<f32>, value: f32) {
    if ring.len() == WINDOW {
        ring.pop_front();
    }
    ring.push_back(value);
}

fn percentile(ring: &VecDeque<f32>, p: f32) -> Option<f32> {
    if ring.is_empty() {
        return None;
    }
    let mut sorted: Vec<f32> = ring.iter().copied().collect();
    sorted.sort_by(f32::total_cmp);
    let idx = ((sorted.len() - 1) as f32 * p).ceil() as usize;
    sorted.get(idx.min(sorted.len() - 1)).copied()
}
