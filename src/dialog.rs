//! The app's questions (close: tray or quit; install an update?) as Windows task dialogs.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::core::{BOOL, HSTRING, PCWSTR};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CloseChoice {
    Tray,
    Quit,
    Cancel,
}

const ID_FIRST: i32 = 100;

/// One dialog: command-link `links` (ids 100, 101, ...), a Cancel/Close button, an optional
/// check box. Returns the button id (None on failure, logged) and the check box.
fn show(
    hwnd: Option<isize>,
    main: &str,
    content: &str,
    links: &[&str],
    common: TASKDIALOG_COMMON_BUTTON_FLAGS,
    verify: Option<&str>,
) -> Option<(i32, bool)> {
    let title = HSTRING::from("YT Music");
    let (main, content) = (HSTRING::from(main), HSTRING::from(content));
    let texts: Vec<HSTRING> = links.iter().map(|t| HSTRING::from(*t)).collect();
    let buttons: Vec<TASKDIALOG_BUTTON> = texts
        .iter()
        .zip(ID_FIRST..)
        .map(|(t, id)| TASKDIALOG_BUTTON { nButtonID: id, pszButtonText: PCWSTR(t.as_ptr()) })
        .collect();
    let verify = verify.map(HSTRING::from);
    let mut cfg = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: HWND(hwnd.unwrap_or(0) as *mut _),
        dwFlags: TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: common,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        pszMainInstruction: PCWSTR(main.as_ptr()),
        pszContent: PCWSTR(content.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: ID_FIRST,
        pszVerificationText: verify.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
        ..Default::default()
    };
    // the app's own icon (resource 1) at the top of the dialog
    match unsafe { GetModuleHandleW(None) } {
        Ok(m) => {
            cfg.hInstance = m.into();
            cfg.Anonymous1.pszMainIcon = PCWSTR(1 as _);
        }
        Err(e) => log::debug!("no module handle for the dialog icon: {e}"),
    }
    let (mut button, mut checked) = (0i32, BOOL(0));
    match unsafe { TaskDialogIndirect(&cfg, Some(&mut button), None, Some(&mut checked)) } {
        Ok(()) => Some((button, checked.as_bool())),
        Err(e) => {
            log::error!("dialog '{main}' failed: {e}");
            None
        }
    }
}

/// Closing the window. Returns the choice and whether "don't ask again" was ticked.
pub fn ask_close(hwnd: isize) -> (CloseChoice, bool) {
    let Some((button, never_ask)) = show(
        Some(hwnd),
        "¿Qué quieres hacer?",
        "Al ocultarlo en la bandeja, la música sigue sonando en modo Solo audio, que gasta menos.",
        &[
            "Ocultar en la bandeja\nLa música sigue sonando. Para volver, haz clic en el icono junto al reloj.",
            "Cerrar la aplicación\nLa música se detiene.",
        ],
        TDCBF_CANCEL_BUTTON,
        Some("No volver a preguntar (se puede cambiar en el menú del icono de la bandeja)"),
    ) else {
        // no dialog (e.g. Common Controls 6 missing): keep the app running, the safe choice
        return (CloseChoice::Tray, false);
    };
    let choice = match button {
        100 => CloseChoice::Tray,
        101 => CloseChoice::Quit,
        _ => CloseChoice::Cancel,
    };
    (choice, never_ask && choice != CloseChoice::Cancel)
}

/// A newer version is out: install it now?
pub fn ask_update(hwnd: Option<isize>, version: &str, notes: &str) -> bool {
    let notes: String = notes.chars().take(600).collect();
    let content = if notes.is_empty() {
        format!("Tienes la versión {}.", env!("CARGO_PKG_VERSION"))
    } else {
        format!("Tienes la versión {}. Novedades:\n\n{notes}", env!("CARGO_PKG_VERSION"))
    };
    show(
        hwnd,
        &format!("Hay una nueva versión de YT Music: {version}"),
        &content,
        &["Actualizar ahora\nSe descarga, se instala y la aplicación se vuelve a abrir (unos segundos).", "Más tarde"],
        TASKDIALOG_COMMON_BUTTON_FLAGS(0),
        None,
    )
    .is_some_and(|(b, _)| b == 100)
}

/// A plain message with a Close button.
pub fn info(hwnd: Option<isize>, main: &str, content: &str) {
    show(hwnd, main, content, &[], TDCBF_CLOSE_BUTTON, None);
}
