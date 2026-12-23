use svelterust::Encoded;
use svelterust::prelude::*;

use crate::geometry::Vector;

pub mod query {
    use super::*;

    pub async fn scaled(Arg(factor): Arg<f64>) -> Result<Encoded<Vector>> {
        Ok(Encoded(Vector {
            x: 3.0 * factor,
            y: 4.0 * factor,
        }))
    }
}
