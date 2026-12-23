//! A device fleet console, with a live query and one WebSocket per open tab.

pub mod fleet;

pub mod routes {
    svelterust::routes!();
}

pub fn app(assets: impl svelterust::assets::Assets) -> svelterust::App {
    svelterust::App::new(routes::bindings(), assets).state(fleet::Fleet::start())
}
