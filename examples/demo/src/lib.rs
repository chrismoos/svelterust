//! The demo is a library, so that integration tests can start it in-process.

pub mod chat;
pub mod db;
pub mod geometry;
pub mod notes;

pub mod routes {
    svelterust::routes!();
}

pub fn app(assets: impl svelterust::assets::Assets) -> svelterust::App {
    notes::register(
        svelterust::App::new(routes::bindings(), assets)
            .state(db::Db::seeded())
            .state(chat::Hub::new()),
    )
}
