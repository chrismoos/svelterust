use svelterust::prelude::*;

use crate::db::Db;

#[derive(Serialize, TS)]
pub struct PostLink {
    slug: String,
    title: String,
}

#[derive(Serialize, TS)]
pub struct LayoutData {
    posts: Vec<PostLink>,
}

pub async fn load(State(db): State<Db>, headers: SetHeaders) -> Result<LayoutData> {
    headers.set("x-blog-posts", &db.posts().len().to_string());
    let posts = db
        .posts()
        .into_iter()
        .map(|p| PostLink {
            slug: p.slug,
            title: p.title,
        })
        .collect();
    Ok(LayoutData { posts })
}
