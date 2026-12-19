use super::{Command, Snapshot, Transport};
use crate::synthesis::audio::{LoopControl, PianoControl, Player, output::OutputSettings};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::Duration,
};

pub(super) fn run(
    rx: Receiver<Command>,
    published: Arc<Mutex<Snapshot>>,
    pending: Arc<AtomicU64>,
    piano: PianoControl,
    looping: LoopControl,
    repaint: eframe::egui::Context,
) {
    let mut player: Option<Player> = None;
    let mut command_error = None;
    let mut settings = OutputSettings::default();
    loop {
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Command::Configure(next)) => {
                if settings.reopens(&next) {
                    // The runtime reloads the project after this, on the new stream.
                    player = None;
                    command_error = None;
                    if let Ok(mut status) = published.lock() {
                        status.error = None;
                        status.audition_error = None;
                        status.control = None;
                        status.ready = false;
                    }
                } else if let Some(player) = &mut player
                    && let Err(error) = player.set_gain(next.linear_gain())
                {
                    command_error = Some(error.to_string());
                }
                settings = next;
            }
            Ok(Command::Audition) => {
                let result = ensure_player(&mut player, &settings, &piano, &looping)
                    .and_then(|player| player.start_output().map_err(|error| error.to_string()));
                if let Ok(mut status) = published.lock() {
                    status.audition_error =
                        result.err().map(|error| format!("Piano preview failed: {error}"));
                }
                repaint.request_repaint();
            }
            Ok(Command::UpdateSource(audio)) => {
                if let Some(player) = &mut player {
                    match player.update_project(audio) {
                        Ok(()) => {
                            if let Ok(mut status) = published.lock()
                                && status.serial == pending.load(Ordering::Acquire)
                            {
                                status.error = None;
                            }
                        }
                        Err(error) => {
                            let error = error.to_string();
                            command_error = Some(error.clone());
                            if let Ok(mut status) = published.lock()
                                && status.serial == pending.load(Ordering::Acquire)
                            {
                                status.error = Some(error);
                            }
                        }
                    }
                }
            }
            Ok(Command::Transport(serial, command)) => {
                let resets_error = !matches!(&command, Transport::Control { .. });
                let result = apply(command, &mut player, &settings, serial, &pending, &piano, &looping);
                match result {
                    Err(error) => command_error = Some(error),
                    Ok(())
                        if resets_error
                            || player.as_ref().and_then(Player::position_seconds).is_some() =>
                    {
                        command_error = None
                    }
                    Ok(()) => {}
                }
                if let Ok(mut status) = published.lock()
                    && serial == pending.load(Ordering::Acquire)
                {
                    status.serial = serial;
                    status.error = command_error.clone();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if let Some(player) = &player {
            player.drain_retired();
        }
        if let Ok(mut status) = published.lock()
            && status.serial == pending.load(Ordering::Acquire)
        {
            status.control = player.as_ref().and_then(Player::control);
            status.ready = player.as_ref().and_then(Player::position_seconds).is_some();
            status.playing = player.as_ref().is_some_and(Player::is_playing);
            status.buffering = player.as_ref().is_some_and(Player::buffering);
            status.position_seconds = player.as_ref().and_then(Player::position_seconds);
            if let Some(error) = player.as_ref().and_then(Player::error) {
                let error = error.to_string();
                if status.error.as_ref() != Some(&error) {
                    status.error = Some(error);
                    repaint.request_repaint();
                }
            }
        }
    }
    piano.set_note(None);
}

fn ensure_player<'a>(
    player: &'a mut Option<Player>,
    settings: &OutputSettings,
    piano: &PianoControl,
    looping: &LoopControl,
) -> Result<&'a mut Player, String> {
    if player.is_none() {
        *player = Some(
            Player::new(settings, piano.clone(), looping.clone())
                .map_err(|error| error.to_string())?,
        );
    }
    Ok(player.as_mut().expect("created player"))
}

fn apply(
    command: Transport,
    player: &mut Option<Player>,
    settings: &OutputSettings,
    serial: u64,
    latest: &AtomicU64,
    piano: &PianoControl,
    looping: &LoopControl,
) -> Result<(), String> {
    match command {
        Transport::Load(audio, seconds, playing) => {
            let player = ensure_player(player, settings, piano, looping)?;
            player.pause();
            if let Err(error) = player.load_project(audio) {
                player.clear();
                return Err(error.to_string());
            }

            player.seek(seconds).map_err(|error| error.to_string())?;
            if serial != latest.load(Ordering::Acquire) {
                return Ok(());
            }
            if playing {
                player.play().map_err(|error| error.to_string())?;
            }
        }
        Transport::Control { playing, seek } => {
            if let Some(player) = player.as_ref()
                && player.position_seconds().is_some()
            {
                if !playing {
                    player.pause();
                }
                if let Some(seconds) = seek {
                    player.seek(seconds).map_err(|error| error.to_string())?;
                }

                if serial != latest.load(Ordering::Acquire) {
                    return Ok(());
                }
                if playing {
                    player.play().map_err(|error| error.to_string())?;
                } else {
                    player.pause();
                }
            }
        }
        Transport::Clear => {
            if let Some(player) = player.as_mut() {
                player.clear();
            }
        }
    }
    Ok(())
}
