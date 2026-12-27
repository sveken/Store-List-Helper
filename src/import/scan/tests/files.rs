use super::super::*;
use std::fmt::Write;

/// A plain, single-page PDF containing only fictional test content.
fn document(commands: &str) -> Vec<u8> {
    let mut doc = String::from("%PDF-1.4\n");
    let mut references = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (i,entry) in [
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F 4 0 R >> >> /Contents 5 0 R >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        format!("<< /Length {} >>\nstream\n{commands}\nendstream", commands.len()),
    ].iter().enumerate() {
        writeln!(&mut references,"{:010} 00000 n ",doc.len()).unwrap();
        writeln!(&mut doc, "{} 0 obj\n{entry}\nendobj",i+1).unwrap();
    }
    let offset = doc.len();
    writeln!(
        &mut doc,
        "{references}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF"
    )
    .unwrap();
    doc.into_bytes()
}

#[test]
fn plain_text_pdf_and_table_with_need_take_different_paths() {
    let list = document("BT /F 12 Tf 60 710 Td (3 x Oat loaf) Tj 0 -28 Td (7 x Rye loaf) Tj ET");
    let parsed = text_order(&list, 1).unwrap().unwrap();
    assert_eq!(
        parsed.lines.iter().map(|l| l.quantity).collect::<Vec<_>>(),
        [3, 7]
    );
    assert!(!parsed.warnings.is_empty());
    let table =
        document("BT /F 12 Tf 60 710 Td (Product  Need  Order) Tj 0 -28 Td (6 x Oat loaf) Tj ET");
    assert!(text_order(&table, 1).unwrap().is_none());
}

#[test]
fn transparent_png_is_composited_on_paper_and_oversized_images_are_rejected() {
    let mut image = image::RgbaImage::new(64, 48);
    image.put_pixel(0, 0, image::Rgba([0, 0, 0, 255]));
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, ImageFormat::Png).unwrap();
    let bytes = png.into_inner();
    let pixels = decode(&bytes, ImageFormat::Png, 64).unwrap();
    assert_eq!(pixels.get_pixel(0, 0)[0], 0);
    assert_eq!(pixels.get_pixel(1, 0)[0], 255);
    assert!(decode(&bytes, ImageFormat::Png, 50).is_err());
    assert!(decode(&bytes[..12], ImageFormat::Png, 64).is_err());
}

fn form() -> Vec<u8> {
    let mut commands = String::from("0.6 w\n");
    for x in [40, 240, 315, 395, 475, 560] {
        writeln!(&mut commands, "{x} 260 m {x} 740 l S").unwrap();
    }
    for row in 0..=20 {
        let y = 740 - 24 * row;
        writeln!(&mut commands, "40 {y} m 560 {y} l S").unwrap();
    }
    for (x, y, text) in [
        (245, 723, "Size"),
        (320, 723, "Special"),
        (400, 723, "Need"),
        (480, 723, "Order"),
        (47, 699, "Rye loaf"),
        (320, 699, "YES"),
        (407, 699, "25"),
        (47, 675, "Oat loaf"),
        (407, 675, "42"),
    ] {
        writeln!(&mut commands, "BT /F 10 Tf {x} {y} Td ({text}) Tj ET").unwrap();
    }
    commands.push_str("1.6 w 516 696 m 516 712 l S");
    document(&commands)
}

#[test]
#[ignore = "requires the local Windows PDF reader and English OCR"]
fn windows_pdf_image_and_text_order() {
    let bytes = form();
    let mut result = pdf(&bytes, &mut |_, _| Ok(())).unwrap();
    assert_eq!(result.pages.len(), 1);
    assert_eq!(result.lines.len(), 19);
    let first = &result.lines[0];
    assert_eq!(first.quantity, 1);
    assert_eq!(first.name.to_ascii_lowercase(), "rye loaf");
    assert!(first.special);
    assert!(result.lines.iter().skip(1).all(Line::blank));
    // Simulate a partial first reading and exercise the real isolated-cell OCR.
    result.lines[0].name = "Rye".into();
    let catalogue = crate::import::product_names(&crate::sample::workspace().products);
    let mut expected = result.clone();
    retry_names(&mut result, &catalogue, || false).unwrap();
    assert_eq!(result.lines[0].retry_name.to_lowercase(), "rye loaf");
    expected.lines[0]
        .retry_name
        .clone_from(&result.lines[0].retry_name);
    assert!(result == expected);
    let mut png = Cursor::new(Vec::new());
    result.pages[0]
        .decode()
        .unwrap()
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let from_image = image(&png.into_inner(), true).unwrap();
    assert_eq!(from_image.lines[0].quantity, 1);
    assert!(from_image.lines[0].special);
    let jpeg = STANDARD.decode(&result.pages[0].jpeg).unwrap();
    let jpeg_order = image(&jpeg, false).unwrap();
    assert_eq!(jpeg_order.lines[0].quantity, 1);
    assert!(jpeg_order.lines[0].special);
    let text = document("BT /F 12 Tf 60 710 Td (3 x Oat loaf) Tj ET");
    let parsed = pdf(&text, &mut |_, _| Ok(())).unwrap();
    assert_eq!(parsed.lines[0].quantity, 3);
    assert!(parsed.lines[0].scan.is_none());
    assert_eq!(parsed.pages.len(), 1);
    let mut damaged = result;
    damaged.pages[0].jpeg = "damaged".into();
    damaged.lines[0].retry_name.clear();
    let before = damaged.clone();
    assert!(retry_names(&mut damaged, &catalogue, || false).is_err());
    assert!(damaged == before);
    assert!(pdf(b"not a valid document", &mut |_, _| Ok(())).is_err());
    assert_eq!(
        pdf(&bytes, &mut |_, _| Err("cancelled".into())).unwrap_err(),
        "cancelled"
    );
}
