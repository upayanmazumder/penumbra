//! The tracker follows a fake MPRIS player.

mod common;

use penumbra_core::{PlaybackStatus, PlayerCommand, PlayerId};
use penumbra_media::{MediaError, MediaEvent, PlayerRules, spawn};

use common::{client, next_event, start};

#[tokio::test]
async fn follows_one_player() {
    let mut fake = start("penumbra_active", "First Song", "Playing").await;
    let (media, mut events) = spawn(client().await, PlayerRules::default()).await.unwrap();

    let MediaEvent::Active(Some(track)) = next_event(&mut events).await else {
        panic!("expected the first track");
    };
    assert_eq!(track.title, "First Song");
    assert_eq!(track.artists, ["Fake Artist"]);
    assert_eq!(track.album, "Fake Album");
    assert_eq!(track.player, PlayerId(fake.name.clone()));
    assert_eq!(
        next_event(&mut events).await,
        MediaEvent::Status(PlaybackStatus::Playing)
    );

    for (command, call) in [
        (PlayerCommand::PlayPause, "PlayPause"),
        (PlayerCommand::Next, "Next"),
        (PlayerCommand::Previous, "Previous"),
        (PlayerCommand::Seek(-5_000_000), "Seek -5000000"),
    ] {
        media.command(command).await.unwrap();
        assert_eq!(fake.next_call().await, call);
    }

    fake.set_status("Paused").await;
    assert_eq!(
        next_event(&mut events).await,
        MediaEvent::Status(PlaybackStatus::Paused)
    );

    fake.set_title("Second Song").await;
    let MediaEvent::Active(Some(track)) = next_event(&mut events).await else {
        panic!("expected the second track");
    };
    assert_eq!(track.title, "Second Song");

    fake.stop().await;
    assert_eq!(next_event(&mut events).await, MediaEvent::Active(None));
    assert_eq!(
        next_event(&mut events).await,
        MediaEvent::Status(PlaybackStatus::Stopped)
    );
    assert!(matches!(
        media.command(PlayerCommand::PlayPause).await,
        Err(MediaError::NoPlayer)
    ));
}
