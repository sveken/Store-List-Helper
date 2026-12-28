//! Open the default desktop mail composer. The user supplies the recipients.
use std::{fs, os::windows::ffi::OsStrExt, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Mapi::{
                LPMAPISENDMAILW, MAPI_DIALOG, MAPI_E_ATTACHMENT_TOO_LARGE, MAPI_E_LOGIN_FAILURE,
                MAPI_E_USER_ABORT, MAPI_LOGON_UI, MapiFileDescW, MapiMessageW,
            },
        },
    },
    core::{s, w},
};

struct Mapi(HMODULE);

#[derive(Debug, PartialEq)]
pub enum EmailError {
    Unavailable(String),
    Cleanup(String),
}

use EmailError::{Cleanup, Unavailable};

impl Drop for Mapi {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

pub fn compose(owner: isize, delivery: &str, pdf: &[u8]) -> Result<bool, EmailError> {
    // The portable app can still start and export files on PCs without MAPI.
    let module =
        unsafe { LoadLibraryExW(w!("mapi32.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        return Err(Unavailable("Windows desktop email is unavailable.".into()));
    }
    let mapi = Mapi(module);
    // The Windows binding supplies the exact ABI for this optional entry point.
    let send: LPMAPISENDMAILW =
        unsafe { std::mem::transmute(GetProcAddress(mapi.0, s!("MAPISendMailW"))) };
    let send = send.ok_or_else(|| Unavailable("Windows could not open desktop email.".into()))?;
    compose_with(delivery, pdf, |message, flags| unsafe {
        send(0, owner as usize, message, flags, 0)
    })
}

fn compose_with(
    delivery: &str,
    pdf: &[u8],
    open: impl FnOnce(&MapiMessageW, u32) -> u32,
) -> Result<bool, EmailError> {
    let temp = tempfile::tempdir()
        .map_err(|e| Unavailable(format!("Cannot prepare an attachment. {e}")))?;
    let path = temp.path().join("Store lists.pdf");
    fs::write(&path, pdf).map_err(|e| Unavailable(format!("Cannot write the attachment. {e}")))?;
    let subject = match delivery.trim() {
        "" => "Store lists".to_owned(),
        label => format!("Store lists - {label}"),
    };
    let mut subject: Vec<u16> = subject.encode_utf16().chain([0]).collect();
    let mut file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut attachment = MapiFileDescW {
        nPosition: u32::MAX, // A separate attachment, not inline in the body.
        lpszPathName: file.as_mut_ptr(),
        ..Default::default()
    };
    let message = MapiMessageW {
        lpszSubject: subject.as_mut_ptr(),
        nFileCount: 1,
        lpFiles: &mut attachment,
        ..Default::default()
    };
    // Keep the buffers and attachment alive throughout the modal call. No
    // recipients are set and there is no silent send path.
    let code = open(&message, MAPI_DIALOG | MAPI_LOGON_UI);
    let result = match code {
        0 => Ok(true),
        MAPI_E_USER_ABORT => Ok(false),
        MAPI_E_LOGIN_FAILURE => Err(Unavailable(
            "Sign in to your desktop email app and try again.".into(),
        )),
        MAPI_E_ATTACHMENT_TOO_LARGE => Err(Unavailable(
            "The PDF is too large for your email app.".into(),
        )),
        _ => Err(Unavailable(format!(
            "Windows could not prepare the email (MAPI {code}). Check your default mail app."
        ))),
    };
    if let Err(error) = temp.close() {
        // A client that accepted the message may still have the file open.
        // Do not suggest resending an email in this case.
        let status = match &result {
            Ok(true) => "PDF passed to your email app.",
            Ok(false) => "Email cancelled.",
            Err(_) => "Could not prepare the email.",
        };
        return Err(Cleanup(format!(
            "{status} Could not remove the temporary attachment at {}. {error}",
            path.display()
        )));
    }
    result
}

#[cfg(test)]
mod tests;
