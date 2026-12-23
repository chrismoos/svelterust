use std::time::Duration;

use svelterust::futures::StreamExt;
use svelterust::prelude::*;
use svelterust::tokio::{self, sync::broadcast::error::RecvError};

use crate::fleet::{Command, Fleet, FleetStats, Update};

const STATS_INTERVAL: Duration = Duration::from_millis(500);

const MAX_OPERATOR: usize = 24;

pub mod query_live {
    use super::*;

    pub async fn stats(State(fleet): State<Fleet>) -> Live<FleetStats> {
        let ticks = tokio_interval(STATS_INTERVAL);
        Live::new(ticks.map(move |_| fleet.stats()))
    }
}

pub mod socket {
    use super::*;

    /// Every open tab holds one session.
    pub async fn session(
        socket: Socket<Command, Update>,
        Arg(operator): Arg<String>,
        State(fleet): State<Fleet>,
    ) -> Result<()> {
        let operator = operator.trim();
        if operator.is_empty() || operator.chars().count() > MAX_OPERATOR {
            return Err(error(
                400,
                format!("Pick an operator name of 1 to {MAX_OPERATOR} characters"),
            ));
        }
        let (console, mut updates, welcome) = fleet.join(operator);
        let (sender, mut commands) = socket.split();
        sender.send(welcome).await?;
        let mut paused = false;
        loop {
            tokio::select! {
                command = commands.recv() => {
                    let Some(command) = command else { break };
                    let reply = match command {
                        Ok(Command::Ping { device }) => fleet.ping(&console.operator, &device).err(),
                        Ok(Command::Note { text }) => fleet.note(&console.operator, &text).err(),
                        Ok(Command::Pause) => {
                            paused = true;
                            sender.send(Update::Feed { paused }).await?;
                            None
                        }
                        Ok(Command::Resume) => {
                            paused = false;
                            sender.send(Update::Feed { paused }).await?;
                            None
                        }
                        Err(_) => Some("Unknown command".to_owned()),
                    };
                    if let Some(reason) = reply {
                        sender.send(Update::Rejected { reason }).await?;
                    }
                }
                update = updates.recv() => match update {
                    Ok(Update::Event { .. }) if paused => {}
                    Ok(update) => sender.send(update).await?,
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                },
            }
        }
        Ok(())
    }
}

fn tokio_interval(period: Duration) -> impl svelterust::futures::Stream<Item = ()> {
    svelterust::futures::stream::unfold(tokio::time::interval(period), |mut interval| async move {
        interval.tick().await;
        Some(((), interval))
    })
}
