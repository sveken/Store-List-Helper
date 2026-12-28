use super::super::*;
use std::fmt::Write;

/// A plain PDF containing only fictional test content.
fn document(pages: &[&str]) -> Vec<u8> {
    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R ", 4 + 2 * i))
        .collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", pages.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    for commands in pages {
        let content = objects.len() + 2;
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
             /Resources << /Font << /F 3 0 R >> >> /Contents {content} 0 R >>"
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{commands}\nendstream",
            commands.len()
        ));
    }
    let mut doc = String::from("%PDF-1.4\n");
    let size = objects.len() + 1;
    let mut references = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for (i, entry) in objects.iter().enumerate() {
        writeln!(&mut references, "{:010} 00000 n ", doc.len()).unwrap();
        writeln!(&mut doc, "{} 0 obj\n{entry}\nendobj", i + 1).unwrap();
    }
    let offset = doc.len();
    writeln!(
        &mut doc,
        "{references}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF"
    )
    .unwrap();
    doc.into_bytes()
}

#[test]
fn plain_text_pdf_and_table_with_need_take_different_paths() {
    let list = document(&["BT /F 12 Tf 60 710 Td (3 x Oat loaf) Tj 0 -28 Td (7 x Rye loaf) Tj ET"]);
    let parsed = text_order(&list, 1).unwrap().unwrap();
    assert_eq!(
        parsed.lines.iter().map(|l| l.quantity).collect::<Vec<_>>(),
        [3, 7]
    );
    assert!(!parsed.warnings.is_empty());
    let table = document(&[
        "BT /F 12 Tf 60 710 Td (Product  Need  Order) Tj 0 -28 Td (6 x Oat loaf) Tj ET",
    ]);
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
    document(&[&commands])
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
    let text = document(&["BT /F 12 Tf 60 710 Td (3 x Oat loaf) Tj ET"]);
    let parsed = pdf(&text, &mut |_, _| Ok(())).unwrap();
    assert_eq!(parsed.lines[0].quantity, 3);
    assert!(parsed.lines[0].scan.is_none());
    assert_eq!(parsed.pages.len(), 1);
    assert!(parsed.pages[0].manual_reason.is_none());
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

fn sideways_form(continued: bool) -> String {
    // Turn the landscape form clockwise. Page two shifts 7 pt to the right
    // and the outer columns bow out by 2.25 pt (about 9 pixels) at mid-page.
    let (shift, bow) = if continued { (7, 3) } else { (0, 0) };
    let mut page = format!("0 -1 1 0 0 {} cm 0.4 w\n", 792 - shift);
    for x in [32_i32, 194, 252, 324, 396, 558, 616, 688, 760] {
        let control = x + (x - 396).signum() * bow;
        writeln!(page, "{x} 90 m {control} 234 {control} 378 {x} 522 c S").unwrap();
    }
    for row in 0..=18 {
        let y = 522 - 24 * row;
        writeln!(page, "32 {y} m 760 {y} l S").unwrap();
    }
    for offset in [0, 364] {
        writeln!(page, "q 1 0 0 1 {offset} 0 cm").unwrap();
        if !continued {
            page.push_str(
                "BT /F 10 Tf 44 505 Td (Product) Tj 162 0 Td (Size) Tj \
                 58 0 Td (Need) Tj 72 0 Td (Order) Tj ET\n",
            );
        }
        let first = if continued { 505 } else { 481 };
        for (y, name) in [(first, "Rye loaf"), (97, "Oat loaf")] {
            writeln!(
                page,
                "BT /F 10 Tf 44 {y} Td ({name}) Tj 220 0 Td (42) Tj ET"
            )
            .unwrap();
            writeln!(page, "1.6 w 360 {} m 360 {} l S", y - 3, y + 13).unwrap();
        }
        // Need only, with no mark in Order.
        page.push_str("BT /F 10 Tf 264 289 Td (25) Tj ET Q\n");
    }
    page
}

#[test]
#[ignore = "requires the local Windows PDF reader and English OCR"]
fn windows_pdf_follows_bowed_columns_on_sideways_continuation() {
    let bytes = document(&[&sideways_form(false), &sideways_form(true)]);
    let result = pdf(&bytes, &mut |_, _| Ok(())).unwrap();
    assert_eq!(result.pages.len(), 2);
    assert!(result.warnings.iter().any(|s| s.contains("Continuation")));
    assert_eq!(result.lines.len(), 2 * (17 + 18));
    let continuation = &result.lines[2 * 17..];
    // Mid-page left edges in points, including the shift and outward bends.
    let pixels = |pt: u32| (pt * result.pages[1].width + 396) / 792;
    for (block, (product, order)) in continuation.chunks(18).zip([(37, 329), (403, 697)]) {
        assert_eq!(block[0].quantity, 1);
        assert_eq!(block[17].quantity, 1);
        assert!(block[1..17].iter().all(Line::blank));
        let source = block[9].scan.as_ref().unwrap();
        assert_eq!(source.page, 1);
        assert!(source.valid(&result.pages));
        assert!(
            source.product.x.abs_diff(pixels(product)) <= 4,
            "{source:?}"
        );
        assert!(source.order.x.abs_diff(pixels(order)) <= 4, "{source:?}");
    }
}

#[test]
#[ignore = "requires the local Windows PDF reader and English OCR"]
fn windows_pdf_keeps_both_neighbours_of_an_unverified_page() {
    let good = sideways_form(false);
    // The same grid still has a Need column. It must not be treated as a
    // continuation or supply quantities when the Order heading is missing.
    let ambiguous = good.replace("(Order)", "(Other)");
    let bytes = document(&[&good, &ambiguous, &good]);
    let result = pdf(&bytes, &mut |_, _| Ok(())).unwrap();
    result.validate().unwrap();
    assert_eq!(result.pages.len(), 3);
    assert_eq!(result.lines.len(), 68);
    assert!(result.pages[1].manual_reason.is_some());
    let original = result.pages[1].decode().unwrap();
    assert!(original.height() > original.width());
    for (rows, page) in result.lines.chunks(34).zip([0, 2]) {
        assert!(result.pages[page].manual_reason.is_none());
        assert!(
            rows.iter()
                .all(|line| line.scan.as_ref().unwrap().page == page)
        );
        assert_eq!(rows.iter().filter(|line| !line.blank()).count(), 4);
        assert!(
            rows.iter()
                .filter(|line| !line.blank())
                .all(|line| line.quantity == 1)
        );
    }
}

#[test]
#[ignore = "requires the local Windows PDF reader and English OCR"]
fn windows_pdf_guided_rescan_recovers_both_blocks_without_order_headings() {
    let ambiguous = sideways_form(false).replace("(Order)", "(Other)");
    let result = pdf(&document(&[&ambiguous]), &mut |_, _| Ok(())).unwrap();
    assert!(result.lines.is_empty());
    assert!(result.pages[0].manual_reason.is_some());
    let sheet = guided::prepare(&result.pages[0], 3).unwrap();
    assert_eq!(sheet.x.len(), 9);
    assert_eq!(sheet.y.len(), 19);
    let column = |i: usize| Area {
        x: sheet.x[i],
        y: sheet.y[1],
        w: sheet.x[i + 1] - sheet.x[i],
        h: sheet.y[18] - sheet.y[1],
    };
    let blocks = [0, 4].map(|i| guided::Block {
        product: column(i),
        order: column(i + 3),
        special: None,
        rows: 17,
    });
    let catalogue = crate::import::product_names(&crate::sample::workspace().products);
    let recovered = guided::rescan(&sheet, &blocks, &catalogue, || false).unwrap();
    recovered.validate().unwrap();
    assert_eq!(recovered.pages.len(), 1);
    assert!(recovered.pages[0].width > recovered.pages[0].height);
    assert_eq!(recovered.lines.len(), 34);
    for block in recovered.lines.chunks(17) {
        assert_eq!(block[0].name.to_lowercase(), "rye loaf");
        assert_eq!(block[0].quantity, 1);
        assert_eq!(block[16].name.to_lowercase(), "oat loaf");
        assert_eq!(block[16].quantity, 1);
        // The printed 25 in Need must stay out of the recovered Order cells.
        assert!(block[1..16].iter().all(Line::blank));
    }
}

#[test]
#[ignore = "requires the local Windows PDF reader"]
fn windows_pdf_separate_totals_need_review_before_combining() {
    let page = "BT /F 12 Tf 60 710 Td (3 x Oat loaf) Tj 0 -28 Td (Total: 1 line, 3 packs) Tj ET";
    let bytes = document(&[page, page]);
    let order = pdf(&bytes, &mut |_, _| Ok(())).unwrap();
    order.validate().unwrap();
    assert!(order.lines.is_empty());
    assert_eq!(order.pages.len(), 2);
    for page in order.pages {
        assert!(page.manual_reason.as_ref().unwrap().contains("one store"));
        page.decode().unwrap();
    }
}
