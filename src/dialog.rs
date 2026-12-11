//! The question asked when the window is closed: hide to the tray or quit.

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

const ID_TRAY: i32 = 100;
const ID_QUIT: i32 = 101;

/// Asks, modal to the window. Returns the choice and whether "don't ask again" was ticked.
pub fn ask_close(hwnd: isize) -> (CloseChoice, bool) {
    let title = HSTRING::from("YT Music");
    let main = HSTRING::from("¿Qué quieres hacer?");
    let content = HSTRING::from("Al ocultarlo en la bandeja, la música sigue sonando en modo Solo audio, que gasta menos.");
    let tray = HSTRING::from("Ocultar en la bandeja\nLa música sigue sonando. Para volver, haz clic en el icono junto al reloj.");
    let quit = HSTRING::from("Cerrar la aplicación\nLa música se detiene.");
    let verify = HSTRING::from("No volver a preguntar (se puede cambiar en el menú del icono de la bandeja)");
    let buttons = [
        TASKDIALOG_BUTTON { nButtonID: ID_TRAY, pszButtonText: PCWSTR(tray.as_ptr()) },
        TASKDIALOG_BUTTON { nButtonID: ID_QUIT, pszButtonText: PCWSTR(quit.as_ptr()) },
    ];
    let mut cfg = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: HWND(hwnd as *mut _),
        dwFlags: TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        pszMainInstruction: PCWSTR(main.as_ptr()),
        pszContent: PCWSTR(content.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: ID_TRAY,
        pszVerificationText: PCWSTR(verify.as_ptr()),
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
    let (mut button, mut never_ask) = (0i32, BOOL(0));
    if let Err(e) = unsafe { TaskDialogIndirect(&cfg, Some(&mut button), None, Some(&mut never_ask)) } {
        // no dialog (e.g. Common Controls 6 missing): keep the app running, the safe choice
        log::error!("close dialog failed, hiding to the tray instead: {e}");
        return (CloseChoice::Tray, false);
    }
    let choice = match button {
        ID_TRAY => CloseChoice::Tray,
        ID_QUIT => CloseChoice::Quit,
        _ => CloseChoice::Cancel,
    };
    (choice, never_ask.as_bool() && choice != CloseChoice::Cancel)
}
