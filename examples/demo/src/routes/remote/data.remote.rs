use svelterust::Validated;
use svelterust::prelude::*;

use crate::db::{Db, Entry};

pub mod query {
    use super::*;

    pub async fn entries(State(db): State<Db>) -> Result<Vec<Entry>> {
        Ok(db.guestbook())
    }

    /// The schema in data.remote.schema.ts trims and upper-cases the text first.
    pub async fn shout(Arg(text): Arg<String>) -> Result<String> {
        Ok(format!("{text}!"))
    }
}

pub mod prerender {
    use super::*;

    /// Computed once and then served from memory.
    pub async fn rules() -> Result<Vec<String>> {
        Ok(vec![
            "Be kind.".into(),
            "Sign with your real name.".into(),
            "Keep it short.".into(),
        ])
    }

    static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// Lets the tests check that a prerender function sees nothing of the visitor.
    pub async fn seen(Arg(n): Arg<u32>, Url(url): Url, cookies: Cookies) -> Result<String> {
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(format!(
            "{} session={} arg={n} call={call}",
            url.origin().ascii_serialization(),
            cookies.get("session").unwrap_or_default(),
        ))
    }
}

pub mod form {
    use super::*;

    #[derive(Deserialize)]
    pub struct Signature {
        name: String,
        message: String,
    }

    #[derive(Serialize, TS)]
    pub struct Signed {
        name: String,
    }

    const MAX_MESSAGE: usize = 140;

    pub async fn sign(
        State(db): State<Db>,
        Validated(input): Validated<Signature>,
    ) -> ActionResult<Signed, String> {
        if input.message.chars().count() > MAX_MESSAGE {
            return Err(fail(
                400,
                format!("Keep it under {MAX_MESSAGE} characters."),
            ));
        }
        let name = input.name;
        db.sign(Entry {
            name: name.clone(),
            message: input.message,
        });
        Ok(Signed { name })
    }

    #[derive(Deserialize)]
    pub struct Draft {
        message: String,
    }

    #[derive(Serialize, TS)]
    pub struct Preview {
        shouted: String,
    }

    /// Submitted by a second button through `buttonProps`.
    pub async fn preview(Form(input): Form<Draft>) -> Result<Preview> {
        Ok(Preview {
            shouted: input.message.to_uppercase(),
        })
    }

    #[derive(Deserialize)]
    pub struct Flag {
        index: usize,
    }

    #[derive(Serialize, TS)]
    pub struct Flagged {
        index: usize,
    }

    /// One instance per entry, through `flag.for(index)`.
    pub async fn flag(Form(input): Form<Flag>) -> Result<Flagged> {
        Ok(Flagged { index: input.index })
    }
}
