use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_DONTADDTORECENT,
    OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};

pub fn files(owner: isize) -> Result<Vec<PathBuf>, String> {
    let mut buffer = vec![0u16; 65_536];
    let filters = "Orders and templates\0*.xlsx;*.xlsm;*.eml;*.txt;*.pdf;*.png;*.jpg;*.jpeg\0Excel workbooks\0*.xlsx;*.xlsm\0Email and text\0*.eml;*.txt\0PDF and scanned forms\0*.pdf;*.png;*.jpg;*.jpeg\0\0"
        .encode_utf16().collect::<Vec<_>>();
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrTitle: windows_sys::w!("Import orders or an Excel template"),
        lpstrFilter: filters.as_ptr(),
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_ALLOWMULTISELECT
            | OFN_DONTADDTORECENT
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // The owner, filter and writable UTF-16 buffer live through the modal call.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(Vec::new())
        } else {
            Err(format!(
                "Windows could not select those files (error {error}). Try fewer files."
            ))
        };
    }
    Ok(selected_paths(&buffer))
}

fn selected_paths(buffer: &[u16]) -> Vec<PathBuf> {
    // Explorer returns one full path, or a folder followed by individual names.
    let mut parts = buffer
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(OsString::from_wide);
    let Some(first) = parts.next() else {
        return vec![];
    };
    let base = PathBuf::from(first);
    let names: Vec<_> = parts.map(|name| base.join(name)).collect();
    if names.is_empty() { vec![base] } else { names }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_and_multi_selection_support_spaces_and_unicode() {
        let decode = |s: &str| selected_paths(&s.encode_utf16().collect::<Vec<_>>());
        assert_eq!(
            decode("D:\\My folder\\order.xlsx\0\0"),
            [PathBuf::from(r"D:\My folder\order.xlsx")]
        );
        assert_eq!(
            decode("D:\\My folder\0Café.xlsm\0New order.eml\0\0"),
            [
                PathBuf::from(r"D:\My folder\Café.xlsm"),
                PathBuf::from(r"D:\My folder\New order.eml")
            ]
        );
    }
}
