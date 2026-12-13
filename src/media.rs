use std::{sync::mpsc, thread};

use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};

#[derive(Default)]
pub struct Media {
    command: Option<mpsc::Sender<bool>>,
}

impl Media {
    pub fn pause(&mut self) {
        if self.command.is_none() {
            let (tx, rx) = mpsc::channel();
            if thread::Builder::new()
                .name("openwhispr-media".into())
                .spawn(move || worker(rx))
                .is_ok()
            {
                self.command = Some(tx);
            }
        }
        self.send(true);
    }

    pub fn resume(&mut self) {
        self.send(false);
    }

    fn send(&mut self, pause: bool) {
        if self
            .command
            .as_ref()
            .is_some_and(|tx| tx.send(pause).is_err())
        {
            self.command = None;
        }
    }
}

fn worker(commands: mpsc::Receiver<bool>) {
    // SAFETY: This is a fresh worker thread. WinRT remains initialized until all sessions drop.
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        return;
    }

    let mut paused = None;
    for pause in commands {
        if pause {
            if paused.is_none() {
                paused = pause_current().ok().flatten();
            }
        } else if let Some(session) = paused.take() {
            resume(&session);
        }
    }
    if let Some(session) = paused.take() {
        resume(&session);
    }

    // SAFETY: We successfully initialized WinRT on this thread.
    unsafe { RoUninitialize() };
}

fn pause_current() -> windows::core::Result<Option<Session>> {
    let session = Manager::RequestAsync()?.get()?.GetCurrentSession()?;
    if session.GetPlaybackInfo()?.PlaybackStatus()? == Playback::Playing
        && session.TryPauseAsync()?.get()?
    {
        return Ok(Some(session));
    }
    Ok(None)
}

fn resume(session: &Session) {
    if session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        == Ok(Playback::Paused)
        && let Ok(operation) = session.TryPlayAsync()
    {
        let _ = operation.get();
    }
}
