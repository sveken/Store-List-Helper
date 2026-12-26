//! Create a new workbook from the reviewed order. No source workbook is opened.
pub(crate) mod snapshot;
mod workbook;

use std::{
    ffi::OsString,
    fs::{self, File},
    io::Write,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetSaveFileNameW, OFN_DONTADDTORECENT, OFN_EXPLORER, OFN_HIDEREADONLY,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

use crate::{model::Workspace, report::PrintOptions};

pub fn save_as(
    owner: isize,
    data: &Workspace,
    options: &PrintOptions,
) -> Result<Option<PathBuf>, String> {
    let Some(path) = choose_path(owner)? else {
        return Ok(None);
    };
    let bytes = workbook::build(data, options)?;
    save(&path, &bytes)?;
    Ok(Some(path))
}

fn choose_path(owner: isize) -> Result<Option<PathBuf>, String> {
    let mut file = vec![0u16; 32_768];
    for (slot, c) in file.iter_mut().zip("Store lists.xlsx".encode_utf16()) {
        *slot = c;
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrTitle: windows_sys::w!("Export store lists to Excel"),
        lpstrFilter: windows_sys::w!("Excel workbook (*.xlsx)\0*.xlsx\0"),
        lpstrDefExt: windows_sys::w!("xlsx"),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_HIDEREADONLY
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_OVERWRITEPROMPT,
        ..Default::default()
    };
    // The owner and UTF-16 buffer remain valid for the entire modal call.
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            code => Err(format!("Windows could not open Save As (0x{code:04X}).")),
        };
    }
    let end = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Ok(Some(PathBuf::from(OsString::from_wide(&file[..end]))))
}

fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // Never change the destination after Windows checks it for replacement.
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"))
        || path
            .file_name()
            .is_none_or(|name| name.as_encoded_bytes().contains(&b':'))
    {
        return Err("Choose a filename ending in .xlsx.".into());
    }
    // Finish writing alongside the destination before replacing a confirmed file.
    let temp = path.with_extension(format!("xlsx.{}.tmp", std::process::id()));
    let mut file = File::create_new(&temp)
        .map_err(|e| format!("Cannot create the export. Try a different folder or name. {e}"))?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = result.and_then(|_| fs::rename(&temp, path)) {
        let mut message =
            format!("Could not save the workbook. Close it if open and retry. {error}");
        if let Err(cleanup) = fs::remove_file(&temp) {
            message.push_str(&format!(" Remove {} manually. {cleanup}", temp.display()));
        }
        return Err(message);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
