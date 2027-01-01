mod app;
mod config;
mod document;
mod privacy;
mod suggestion;
mod transport;

use std::sync::mpsc;

fn main() {
    let (tx, rx) = mpsc::sync_channel(24);
    let reader = tx.clone();
    std::thread::spawn(move || transport::read_host(reader));
    let mut app = app::App::new(tx);
    app.run(rx);
}
