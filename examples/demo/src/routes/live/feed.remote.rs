use std::time::Duration;

use svelterust::futures::{StreamExt, stream};
use svelterust::prelude::*;
use svelterust::tokio;

use crate::chat::{Heard, Hub, Said};

const TICK: Duration = Duration::from_millis(100);

const COUNT: u32 = 5;

#[derive(Serialize, Deserialize, TS)]
pub struct Shout {
    pub text: String,
}

#[derive(Serialize, Deserialize, TS)]
pub struct Echo {
    pub text: String,
}

pub mod query_live {
    use super::*;

    pub async fn counter(Arg(start): Arg<u32>) -> Result<Live<u32>> {
        let values = stream::iter(start..start + COUNT).then(|n| async move {
            tokio::time::sleep(TICK).await;
            n
        });
        Ok(Live::new(values))
    }

    /// The browser never sees the repeated value.
    pub async fn failing() -> Live<u32> {
        Live::try_new(stream::iter([Ok(1), Ok(1), Err(error(418, "Out of tea"))]))
    }
}

pub mod socket {
    use super::*;

    /// A message that is not a `Shout` gets an error reply, and the socket stays open.
    pub async fn echo(mut socket: Socket<Shout, Echo>, Arg(prefix): Arg<String>) -> Result<()> {
        while let Some(message) = socket.recv().await {
            let text = match message {
                Ok(shout) => format!("{prefix}{}", shout.text.to_uppercase()),
                Err(_) => "not a shout".to_owned(),
            };
            socket.send(Echo { text }).await?;
        }
        Ok(())
    }

    pub async fn reverse(mut socket: Socket<Binary, Binary>) -> Result<()> {
        while let Some(message) = socket.recv().await {
            let mut bytes = message?.0.to_vec();
            bytes.reverse();
            socket.send(Binary(bytes.into())).await?;
        }
        Ok(())
    }

    /// Returning closes the socket normally.
    pub async fn countdown(socket: Socket<Shout, u32>) -> Result<()> {
        for n in (1..=3).rev() {
            socket.send(n).await?;
        }
        Ok(())
    }

    /// An expected error closes the socket with its status.
    pub async fn members_only(_socket: Socket<Shout, Echo>) -> Result<()> {
        Err(error(403, "Members only"))
    }

    pub async fn room(
        socket: Socket<Said, Heard>,
        Arg(name): Arg<String>,
        State(hub): State<Hub>,
    ) -> Result<()> {
        let (sender, mut receiver) = socket.split();
        let mut heard = hub.subscribe();
        let relay = tokio::spawn(async move {
            while let Ok(message) = heard.recv().await {
                if sender.send(message).await.is_err() {
                    return;
                }
            }
        });
        hub.say("server", format!("{name} joined"));
        while let Some(said) = receiver.recv().await {
            if let Ok(said) = said {
                hub.say(&name, said.text);
            }
        }
        relay.abort();
        hub.say("server", format!("{name} left"));
        Ok(())
    }
}
