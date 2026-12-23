use std::time::Duration;

use svelterust::prelude::*;

#[derive(Serialize, TS)]
pub struct Comment {
    author: String,
    text: String,
}

#[derive(Serialize, TS)]
pub struct PageData {
    title: String,
    comments: Streamed<Vec<Comment>>,
    flaky: Streamed<String>,
}

/// `title` arrives with the page. `comments` and `flaky` follow over the same response.
pub async fn load() -> Result<PageData> {
    Ok(PageData {
        title: "Streaming".into(),
        comments: Streamed::new(async {
            svelterust::tokio::time::sleep(Duration::from_millis(400)).await;
            Ok(vec![
                Comment {
                    author: "Ferris".into(),
                    text: "Worth the wait.".into(),
                },
                Comment {
                    author: "Svelte".into(),
                    text: "Still rendering on the server.".into(),
                },
            ])
        }),
        flaky: Streamed::new(async {
            svelterust::tokio::time::sleep(Duration::from_millis(200)).await;
            Err(error(503, "The flaky service is down"))
        }),
    })
}
