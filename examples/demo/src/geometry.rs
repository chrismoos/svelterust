//! Reaches components as an instance of `Vector` in `#lib/vector.ts`.

use serde::Serialize;
use svelterust::Transport;

#[derive(Debug, Clone, Serialize)]
pub struct Vector {
    pub x: f64,
    pub y: f64,
}

impl Transport for Vector {
    const NAME: &'static str = "Vector";
    const TS: &'static str = "import('#lib/vector').Vector";
}
