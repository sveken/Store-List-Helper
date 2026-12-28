use super::*;
use std::path::PathBuf;
use windows::core::PCWSTR;

#[test]
fn composer_receives_one_private_copy_and_waits_for_the_user() {
    let mut path = PathBuf::new();
    let pdf = b"fixture PDF bytes";
    let result = compose_with("Café / Wednesday", pdf, |message, flags| {
        assert_ne!(flags & MAPI_DIALOG, 0);
        assert_eq!(message.nRecipCount, 0);
        assert!(message.lpRecips.is_null());
        assert_eq!(message.nFileCount, 1);
        let attachment = unsafe { &*message.lpFiles };
        assert_eq!(attachment.nPosition, u32::MAX);
        let subject = unsafe { PCWSTR(message.lpszSubject).to_string().unwrap() };
        assert_eq!(subject, "Store lists - Café / Wednesday");
        path = unsafe { PCWSTR(attachment.lpszPathName).to_string().unwrap() }.into();
        assert_eq!(path.file_name().unwrap(), "Store lists.pdf");
        assert_eq!(fs::read(&path).unwrap(), pdf);
        0
    });
    assert_eq!(result, Ok(true));
    assert!(!path.exists());
}

#[test]
fn cancelling_email_and_a_missing_client_are_distinct_and_clean_up() {
    for code in [MAPI_E_USER_ABORT, 26] {
        let mut path = PathBuf::new();
        let result = compose_with("", b"attachment", |message, _| {
            let attachment = unsafe { &*message.lpFiles };
            path = unsafe { PCWSTR(attachment.lpszPathName).to_string().unwrap() }.into();
            assert!(path.exists());
            code
        });
        if code == MAPI_E_USER_ABORT {
            assert_eq!(result, Ok(false));
        } else {
            assert!(matches!(result, Err(Unavailable(_))));
        }
        assert!(!path.exists());
    }
}

#[test]
fn accepted_mail_with_a_locked_attachment_reports_cleanup_instead_of_retrying() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    let mut path = PathBuf::new();
    let mut lock = None;
    let result = compose_with("", b"PDF", |message, _| {
        let attachment = unsafe { &*message.lpFiles };
        path = unsafe { PCWSTR(attachment.lpszPathName).to_string().unwrap() }.into();
        lock = Some(
            fs::File::options()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&path)
                .unwrap(),
        );
        0
    });
    drop(lock);
    if path.exists() {
        fs::remove_file(&path).unwrap();
        fs::remove_dir(path.parent().unwrap()).unwrap();
    }
    assert!(
        matches!(result, Err(Cleanup(message)) if message.contains("PDF passed") && message.contains("Store lists.pdf"))
    );
}

#[test]
#[ignore = "Uses Microsoft Print to PDF and a simulated email client"]
fn microsoft_print_to_pdf_attachment_matches_a_saved_multipage_list() {
    use crate::{export, model::Product, report::PrintOptions, sample, winprint};
    use std::sync::atomic::AtomicBool;

    let mut data = sample::highlighted_workspace();
    for id in 100..130 {
        data.products.push(Product {
            id,
            name: format!("Sample {id}"),
            lists: vec![1],
        });
    }
    let mut options = PrintOptions::default();
    options.layouts.get_mut(1).fit = false;
    let pages = data.list(1).unwrap().pages(&data, &options);
    assert_eq!(pages.len(), 2);
    let pdf = winprint::render_pdf(&pages, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("Packing list.pdf");
    export::save(&saved, &pdf, export::Format::Pdf).unwrap();
    let result = compose_with(&data.delivery, &pdf, |message, _| {
        assert_eq!((message.nRecipCount, message.nFileCount), (0, 1));
        let attachment = unsafe { &*message.lpFiles };
        let path = unsafe { PCWSTR(attachment.lpszPathName).to_string().unwrap() };
        let bytes = fs::read(path).unwrap();
        assert!(bytes == fs::read(&saved).unwrap());
        let document = pdf_extract::Document::load_mem(&bytes).unwrap();
        assert_eq!(document.get_pages().len(), 2);
        assert!(!document.trailer.has(b"Info"));
        MAPI_E_USER_ABORT
    });
    assert_eq!(result, Ok(false));
}
