//! Prints the track and status changes of the active MPRIS player.
//!
//! Run it with `cargo run -p penumbra-media --example watch`.
//! Pass globs to prefer players, for example `watch spotify`.

use penumbra_media::{ArtCache, MediaEvent, PlayerRules, spawn};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let rules = PlayerRules {
        prefer: std::env::args().skip(1).collect(),
        ignore: Vec::new(),
    };
    let conn = zbus::Connection::session().await?;
    let art = ArtCache::new(penumbra_core::paths::cache_dir()?);
    let (_media, mut events) = spawn(conn, rules).await?;
    println!("Watching MPRIS players. Press Ctrl+C to stop.");
    while let Some(event) = events.recv().await {
        match event {
            MediaEvent::Active(Some(track)) => {
                println!(
                    "track: {} by {} on {} [{}]",
                    track.title,
                    track.artists.join(", "),
                    track.album,
                    track.player
                );
                if let Some(url) = &track.art_url {
                    match art.resolve(url).await {
                        Ok(path) => println!("  art: {}", path.display()),
                        Err(error) => println!("  art: {error}"),
                    }
                }
            }
            MediaEvent::Active(None) => println!("track: none"),
            MediaEvent::Status(status) => println!("status: {status}"),
        }
    }
    Ok(())
}
