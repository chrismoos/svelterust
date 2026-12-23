use svelterust::prelude::*;

use crate::db::Db;

pub mod query {
    use super::*;

    pub async fn likes(Arg(key): Arg<String>, State(db): State<Db>) -> Result<u32> {
        Ok(db.likes(&key))
    }
}

pub mod command {
    use super::*;

    pub async fn like(Arg(key): Arg<String>, State(db): State<Db>) -> Result<u32> {
        if key.is_empty() {
            return Err(error(400, "Nothing to like"));
        }
        Ok(db.like(&key))
    }
}

pub mod query_batch {
    use super::*;

    /// Components call it with one key at a time.
    pub async fn likes_of(Arg(keys): Arg<Vec<String>>, State(db): State<Db>) -> Result<Vec<u32>> {
        Ok(keys.iter().map(|k| db.likes(k)).collect())
    }
}
