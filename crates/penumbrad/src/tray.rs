use std::sync::Arc;

use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem, Submenu};
use ksni::{Handle, MenuItem, TrayMethods};
use penumbra_core::Command;
use penumbra_core::config::{ColorSource, Config};
use penumbra_ipc::EffectInfo;
use tokio::sync::{mpsc, oneshot, watch};

use crate::service::{Action, Response};

#[derive(Clone, PartialEq, Eq)]
struct State {
    visible: bool,
    enabled: bool,
    effect: String,
    colors: ColorSource,
}

impl From<&Config> for State {
    fn from(config: &Config) -> Self {
        Self {
            visible: config.tray,
            enabled: config.enabled,
            effect: config.effect.clone(),
            colors: config.colors.source,
        }
    }
}

pub(crate) struct Tray {
    state: watch::Sender<State>,
}

impl Tray {
    pub(crate) fn start(
        config: &Config,
        effects: &[EffectInfo],
        actions: mpsc::Sender<(Action, Response)>,
    ) -> Self {
        let effects = effects.iter().map(|effect| effect.name.clone()).collect();
        let (state, changes) = watch::channel(State::from(config));
        tokio::spawn(run(effects, actions, changes));
        Self { state }
    }

    pub(crate) fn update(&self, config: &Config) {
        self.state.send_if_modified(|state| {
            if state.visible == config.tray
                && state.enabled == config.enabled
                && state.effect == config.effect
                && state.colors == config.colors.source
            {
                return false;
            }
            *state = State::from(config);
            true
        });
    }
}

async fn run(
    effects: Arc<[String]>,
    actions: mpsc::Sender<(Action, Response)>,
    mut changes: watch::Receiver<State>,
) {
    let mut handle: Option<Handle<Icon>> = None;
    loop {
        let state = changes.borrow_and_update().clone();
        if !state.visible {
            if let Some(handle) = handle.take() {
                handle.shutdown().await;
            }
        } else if let Some(handle) = handle.as_ref().filter(|handle| !handle.is_stopped()) {
            handle.update(move |tray| tray.state = state).await;
        } else {
            let tray = Icon {
                state,
                effects: Arc::clone(&effects),
                actions: actions.clone(),
            };
            match tray.assume_sni_available(true).spawn().await {
                Ok(spawned) => handle = Some(spawned),
                Err(error) => tracing::warn!(%error, "could not register the tray icon"),
            }
        }
        if changes.changed().await.is_err() {
            break;
        }
    }
    if let Some(handle) = handle {
        handle.shutdown().await;
    }
}

struct Icon {
    state: State,
    effects: Arc<[String]>,
    actions: mpsc::Sender<(Action, Response)>,
}

impl Icon {
    fn send(&self, action: Action) {
        let actions = self.actions.clone();
        tokio::spawn(async move {
            let (reply, response) = oneshot::channel();
            if actions.send((action, reply)).await.is_ok()
                && let Ok(Err(error)) = response.await
            {
                tracing::warn!(%error, "tray action failed");
            }
        });
    }

    fn effect_menu(&self) -> MenuItem<Self> {
        Submenu {
            label: "Effect".into(),
            submenu: vec![
                RadioGroup {
                    selected: self
                        .effects
                        .iter()
                        .position(|effect| *effect == self.state.effect)
                        .unwrap_or(0),
                    options: self
                        .effects
                        .iter()
                        .map(|label| RadioItem {
                            label: label.clone(),
                            ..RadioItem::default()
                        })
                        .collect(),
                    select: Box::new(|tray: &mut Self, effect, _| {
                        if let Some(effect) = tray.effects.get(effect) {
                            tray.send(Action::Command(Command::SetEffect(effect.clone())));
                        }
                    }),
                }
                .into(),
            ],
            ..Submenu::default()
        }
        .into()
    }

    fn colors_menu(&self) -> MenuItem<Self> {
        Submenu {
            label: "Colors".into(),
            submenu: vec![
                RadioGroup {
                    selected: usize::from(self.state.colors == ColorSource::Custom),
                    options: ["Album", "Custom"]
                        .into_iter()
                        .map(|label| RadioItem {
                            label: label.into(),
                            ..RadioItem::default()
                        })
                        .collect(),
                    select: Box::new(|tray: &mut Self, color, _| {
                        if let Some(source) = ["album", "custom"].get(color) {
                            tray.send(Action::Command(Command::SetSetting {
                                key: "colors.source".into(),
                                value: toml::Value::String((*source).into()),
                            }));
                        }
                    }),
                }
                .into(),
            ],
            ..Submenu::default()
        }
        .into()
    }
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        "dev.upayan.Penumbra".into()
    }

    fn icon_name(&self) -> String {
        "audio-x-generic".into()
    }

    fn title(&self) -> String {
        "Penumbra".into()
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            CheckmarkItem {
                label: "Enabled".into(),
                checked: self.state.enabled,
                activate: Box::new(|tray: &mut Self, _| {
                    tray.send(Action::Command(Command::SetEnabled(!tray.state.enabled)))
                }),
                ..CheckmarkItem::default()
            }
            .into(),
            self.effect_menu(),
            self.colors_menu(),
            StandardItem {
                label: "Show cover".into(),
                activate: Box::new(|tray: &mut Self, _| {
                    tray.send(Action::Command(Command::ShowCover))
                }),
                ..StandardItem::default()
            }
            .into(),
            StandardItem {
                label: "Settings".into(),
                activate: Box::new(|tray: &mut Self, _| tray.send(Action::Settings)),
                ..StandardItem::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self, _| tray.send(Action::Quit)),
                ..StandardItem::default()
            }
            .into(),
        ]
    }
}
