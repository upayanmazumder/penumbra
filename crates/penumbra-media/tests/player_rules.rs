//! Ignore rules, prefer order and `NoPlayer` against fake players.
//!
//! The scenarios share the session bus, so they run in order inside one test.

mod common;

use penumbra_core::{PlaybackStatus, PlayerCommand};
use penumbra_media::{MediaError, MediaEvent, PlayerRules, spawn};

use common::{client, next_event, next_title, start};

fn rules(prefer: &[&str], ignore: &[&str]) -> PlayerRules {
    PlayerRules {
        prefer: prefer.iter().map(|s| (*s).to_owned()).collect(),
        ignore: ignore.iter().map(|s| (*s).to_owned()).collect(),
    }
}

#[tokio::test]
async fn rules_pick_the_active_player() -> anyhow::Result<()> {
    no_player_without_players().await?;
    ignored_players_never_win().await?;
    prefer_order_comes_first().await?;
    most_recent_player_wins().await
}

async fn no_player_without_players() -> anyhow::Result<()> {
    let (media, _events) = spawn(client().await, PlayerRules::default()).await?;
    assert!(matches!(
        media.command(PlayerCommand::PlayPause).await,
        Err(MediaError::NoPlayer)
    ));
    Ok(())
}

async fn ignored_players_never_win() -> anyhow::Result<()> {
    let ignored = start("ignoredplayer.instance_1", "Hidden", "Playing").await;
    let (media, mut events) = spawn(client().await, rules(&[], &["ignored*"])).await?;
    assert!(matches!(
        media.command(PlayerCommand::Next).await,
        Err(MediaError::NoPlayer)
    ));

    ignored.set_title("Still Hidden").await;
    let allowed = start("allowed", "Allowed", "Paused").await;
    assert_eq!(next_title(&mut events).await, "Allowed");
    assert_eq!(
        next_event(&mut events).await,
        MediaEvent::Status(PlaybackStatus::Paused)
    );

    ignored.stop().await;
    allowed.stop().await;
    Ok(())
}

async fn prefer_order_comes_first() -> anyhow::Result<()> {
    let first = start("pref_first", "First", "Playing").await;
    let second = start("pref_second", "Second", "Playing").await;
    let (_media, mut events) =
        spawn(client().await, rules(&["pref_second", "pref_*"], &[])).await?;
    assert_eq!(next_title(&mut events).await, "Second");
    assert_eq!(
        next_event(&mut events).await,
        MediaEvent::Status(PlaybackStatus::Playing)
    );

    first.set_status("Paused").await;
    first.set_status("Playing").await;
    second.set_title("Second Again").await;
    assert_eq!(next_title(&mut events).await, "Second Again");

    second.set_status("Paused").await;
    assert_eq!(next_title(&mut events).await, "First");

    first.stop().await;
    second.stop().await;
    Ok(())
}

async fn most_recent_player_wins() -> anyhow::Result<()> {
    let older = start("recent_older", "Older", "Playing").await;
    let (_media, mut events) = spawn(client().await, PlayerRules::default()).await?;
    assert_eq!(next_title(&mut events).await, "Older");
    assert_eq!(
        next_event(&mut events).await,
        MediaEvent::Status(PlaybackStatus::Playing)
    );

    let newer = start("recent_newer", "Newer", "Playing").await;
    assert_eq!(next_title(&mut events).await, "Newer");

    older.set_status("Paused").await;
    older.set_status("Playing").await;
    assert_eq!(next_title(&mut events).await, "Older");

    older.set_status("Paused").await;
    newer.set_status("Paused").await;
    assert_eq!(next_title(&mut events).await, "Newer");
    assert_eq!(
        next_event(&mut events).await,
        MediaEvent::Status(PlaybackStatus::Paused)
    );

    older.stop().await;
    newer.stop().await;
    Ok(())
}
