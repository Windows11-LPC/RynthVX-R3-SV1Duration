//! Deleting voicebank and instrument products from the Product Manager: one
//! request and confirmation flow, with the chosen paths moved to the Trash on a
//! worker thread.

mod modal;

use crate::{app::App, synthesis::install::Product};
use eframe::egui::*;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, TryRecvError},
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Voice,
    Instrument,
}

impl Kind {
    fn title(self) -> &'static str {
        crate::i18n::t(match self {
            Self::Voice => "Delete Voicebank",
            Self::Instrument => "Delete Instrument",
        })
    }

    pub fn menu_label(self) -> &'static str {
        crate::i18n::t(match self {
            Self::Voice => "Delete Voicebank...",
            Self::Instrument => "Delete Instrument...",
        })
    }

    fn rescan(self, app: &mut App) {
        match self {
            Self::Voice => app.synthesis.rescan_voices(),
            Self::Instrument => app.synthesis.rescan_instruments(),
        }
    }

    fn finished(self, app: &mut App, result: Result<(), String>) {
        match (self, result) {
            (Self::Voice, Ok(())) => app.status = crate::i18n::t("Voicebank deleted.").into(),
            (Self::Instrument, Ok(())) => app.status = crate::i18n::t("Instrument deleted.").into(),
            (Self::Voice, Err(error)) => app.error = Some(crate::lformat!("Could not delete the voicebank: {error}")),
            (Self::Instrument, Err(error)) => app.error = Some(crate::lformat!("Could not delete the instrument: {error}")),
        }
        self.rescan(app);
    }
}

#[derive(Clone)]
struct Request {
    kind: Kind,
    name: String,
    labels: Vec<String>,
    product: Arc<Product>,
    /// Index into `labels`; `labels.len()` stands for every version.
    choice: usize,
    targets: Result<Vec<PathBuf>, String>,
}

impl Request {
    fn choose(&mut self, choice: usize) {
        self.choice = choice;
        let selected: Vec<usize> = if choice < self.labels.len() {
            vec![choice]
        } else {
            (0..self.labels.len()).collect()
        };
        self.targets = self.product.targets(&selected);
    }
}

#[derive(Clone, Default)]
struct State {
    request: Option<Request>,
    result: Option<Completion>,
}

type Completion = Arc<Mutex<Receiver<Result<(), String>>>>;

fn state_id() -> Id {
    Id::new("product-removal")
}

/// Every scanned voice and instrument folder, which deletion never removes.
pub fn roots(app: &App) -> Vec<PathBuf> {
    let settings = &app.synthesis.library.settings;
    crate::synthesis::install::library_roots(
        settings.scan_roots().into_iter().map(|(_, path)| path).chain(settings.instruments.scan_roots()),
    )
}

pub fn busy(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<State>(state_id()).is_some_and(|state| state.result.is_some()))
}

/// Ask to delete revisions of `product`, one `labels` entry per revision,
/// preselecting the revision at `current`.
pub fn request(ctx: &Context, kind: Kind, name: &str, labels: Vec<String>, current: usize, product: Product) {
    let mut request = Request {
        kind,
        name: name.to_owned(),
        labels,
        product: Arc::new(product),
        choice: 0,
        targets: Ok(Vec::new()),
    };
    request.choose(current.min(request.labels.len().saturating_sub(1)));
    ctx.data_mut(|data| data.insert_temp(state_id(), State { request: Some(request), result: None }));
}

pub fn dialog(app: &mut App, ctx: &Context) {
    let mut state = ctx.data(|data| data.get_temp::<State>(state_id())).unwrap_or_default();
    if let Some(receiver) = &state.result {
        let result = receiver
            .lock()
            .map_err(|_| TryRecvError::Disconnected)
            .and_then(|receiver| receiver.try_recv());
        let kind = state.request.as_ref().map(|request| request.kind);
        match (result, kind) {
            (Err(TryRecvError::Empty), _) => {}
            (Ok(result), Some(kind)) => {
                kind.finished(app, result);
                state = State::default();
            }
            _ => {
                app.error = Some(crate::i18n::t("The deletion could not be completed.").into());
                state = State::default();
            }
        }
    } else if let Some(request) = state.request.as_mut() {
        match modal::show(ctx, request) {
            Some(true) => {
                if let Ok(paths) = request.targets.clone() {
                    let (sender, receiver) = mpsc::sync_channel(1);
                    let repaint = ctx.clone();
                    match std::thread::Builder::new().name("delete-product".into()).spawn(move || {
                        let _ = sender.send(trash::delete_all(paths).map_err(|error| error.to_string()));
                        repaint.request_repaint();
                    }) {
                        Ok(_) => state.result = Some(Arc::new(Mutex::new(receiver))),
                        Err(error) => {
                            app.error = Some(error.to_string());
                            state = State::default();
                        }
                    }
                }
            }
            Some(false) => state = State::default(),
            None => {}
        }
    }
    ctx.data_mut(|data| data.insert_temp(state_id(), state));
}
