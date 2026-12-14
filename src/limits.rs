//! Public resource ceilings shared by native and wasm32.
pub const MATRIX_ELEMENTS: usize = 100_000;
pub const WORKSPACE_SCALARS: usize = 2 * MATRIX_ELEMENTS;
pub const LINEAR_WORK: usize = 40_000_000;
pub const GRID_CASES: usize = 4096;
pub const GRID_WORK: usize = 60_000_000;
pub const MODEL_WORK: usize = 30_000_000;
pub const SAMPLES: usize = 100_001;
pub const CHANNELS: usize = 12;
pub const WAVE_BYTES: usize = 64 * 1024 * 1024;
pub const SPARSE_ENTRIES: usize = 300_000;
pub const SCRIPT_WORK: u64 = 200_000_000;
