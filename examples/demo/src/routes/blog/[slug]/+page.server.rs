use svelterust::prelude::*;

use super::Params;
use crate::db::{Db, Post};

pub const PRERENDER: bool = true;

#[derive(Serialize, TS)]
pub struct PageData {
    post: Post,
}

pub async fn load(params: Params, State(db): State<Db>) -> Result<PageData> {
    match db.post(&params.slug) {
        Some(post) => Ok(PageData { post }),
        None => Err(error(
            404,
            format!("There is no post called {}", params.slug),
        )),
    }
}

/// The pages to prerender.
pub async fn entries() -> Vec<Params> {
    Db::seeded()
        .posts()
        .into_iter()
        .map(|p| Params { slug: p.slug })
        .collect()
}
