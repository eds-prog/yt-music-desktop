//! The Windows media panel (next to the volume flyout) and the keyboard's media keys.
//!
//! WebView2 doesn't register the page's media session with Windows, so this does it from
//! the window's side: SystemMediaTransportControls for our HWND, fed with what the page
//! reports, and its buttons sent back to the page as player-bar clicks.

use windows::Foundation::{TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{HSTRING, Result};

/// A media button pressed, for the page.
#[derive(Debug, Clone, Copy)]
pub enum Button {
    PlayPause,
    Next,
    Previous,
}

pub struct Media {
    smtc: SystemMediaTransportControls,
}

impl Media {
    /// `on_button` runs on a WinRT thread: it should only forward the press to the loop.
    pub fn new(hwnd: isize, on_button: impl Fn(Button) + Send + 'static) -> Result<Self> {
        let interop = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(hwnd as *mut _))? };
        smtc.SetIsEnabled(true)?;
        smtc.SetIsPlayEnabled(true)?;
        smtc.SetIsPauseEnabled(true)?;
        smtc.SetIsNextEnabled(true)?;
        smtc.SetIsPreviousEnabled(true)?;
        smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
        smtc.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            let button = args.ok()?.Button()?;
            match button {
                // the page toggles, so Play and Pause both mean "the other state"
                SystemMediaTransportControlsButton::Play
                | SystemMediaTransportControlsButton::Pause => on_button(Button::PlayPause),
                SystemMediaTransportControlsButton::Next => on_button(Button::Next),
                SystemMediaTransportControlsButton::Previous => on_button(Button::Previous),
                other => log::debug!("media button {other:?} ignored"),
            }
            Ok(())
        }))?;
        Ok(Self { smtc })
    }

    pub fn set_playing(&self, playing: bool) -> Result<()> {
        self.smtc.SetPlaybackStatus(if playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })
    }

    pub fn set_track(&self, title: &str, artist: &str, album: &str, art: &str) -> Result<()> {
        let d = self.smtc.DisplayUpdater()?;
        d.ClearAll()?;
        d.SetType(MediaPlaybackType::Music)?;
        let p = d.MusicProperties()?;
        p.SetTitle(&HSTRING::from(title))?;
        p.SetArtist(&HSTRING::from(artist))?;
        p.SetAlbumTitle(&HSTRING::from(album))?;
        if art.starts_with("https://") {
            // Windows downloads the cover itself when the panel shows it
            match Uri::CreateUri(&HSTRING::from(art)).and_then(|u| RandomAccessStreamReference::CreateFromUri(&u)) {
                Ok(r) => d.SetThumbnail(&r)?,
                Err(e) => log::warn!("cover {art} unusable: {e}"),
            }
        }
        d.Update()
    }
}
