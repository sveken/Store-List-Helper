use super::*;

#[test]
fn reads_only_the_decoded_plain_text_alternative() {
    let email = concat!(
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/alternative; boundary=example\r\n\r\n",
        "--example\r\n",
        "Content-Type: text/plain; charset=utf-8\r\n",
        "Content-Transfer-Encoding: quoted-printable\r\n\r\n",
        "Fresh\r\n",
        "0 x Buns (001, dozen)\r\n",
        "3X Caf=C3=A9 rolls (1) =\r\n",
        "(002, tray of 6)\r\n",
        "Total: 1 line, 3 packs\r\n",
        "--example\r\n",
        "Content-Type: text/html\r\n\r\n",
        "<p>3X Café rolls (1) (002, tray of 6)</p>\r\n",
        "--example--\r\n",
    );
    let order = parse_eml(email.as_bytes()).unwrap();
    assert_eq!(
        order.lines,
        [Line {
            name: "Café rolls (1)".into(),
            code: "002".into(),
            size: "tray of 6".into(),
            quantity: 3,
            special: false,
            location: "Line 3".into(),
            ..Line::default()
        }]
    );
    assert!(order.warnings.is_empty());
}

#[test]
fn reads_pasted_rows_with_or_without_codes_and_checks_the_delivery_note() {
    let input = "\u{feff}2x Rolls (4)\n> 1 × Bread (, loaf)\n> For delivery: Tue\n";
    let order = parse_text(&format!("{input}For Tuesday delivery")).unwrap();
    assert_eq!(order.lines.len(), 2);
    assert_eq!(order.lines[0].name, "Rolls (4)");
    assert_eq!(order.lines[1].size, "loaf");
    assert!(order.lines[1].code.is_empty());
    assert!(order.warnings.is_empty());

    let order = parse_text(&format!("{input}For Friday delivery")).unwrap();
    assert!(
        order
            .warnings
            .iter()
            .any(|w| w.contains("delivery") && w.contains("Tuesday") && w.contains("Friday"))
    );
}

#[test]
fn warns_on_wrong_line_count_wrong_pack_count_or_unreadable_total() {
    for total in ["2 lines, 3 packs", "1 line, 9 packs", "unknown"] {
        let order = parse_text(&format!("0 x Buns\n3 x Rolls\nTotal: {total}")).unwrap();
        assert_eq!(order.lines.len(), 1);
        assert_eq!(order.warnings.len(), 1);
    }
}

#[test]
fn rejects_invalid_rows_even_when_other_rows_are_valid() {
    for bad in [
        "-1x Rolls",
        "1.5 x Rolls",
        "10000 x Rolls",
        "x Rolls",
        "1O x Rolls",
        "1x",
        "1x (002, box)",
        "1x Rolls (002, box",
    ] {
        let error = parse_text(&format!("2 x Bread\n{bad}")).unwrap_err();
        assert!(error.to_lowercase().contains("line 2"), "{bad}: {error}");
    }
}

#[test]
fn rejects_empty_orders_and_items_from_a_second_order() {
    assert!(parse_text("Hello\n0 x Rolls").is_err());
    assert!(parse_text("2 x Rolls\nTotal: 1 line, 2 packs\n1 x Bread").is_err());
    assert!(parse_eml(b"Content-Type: text/html\r\n\r\n<div>2 x Rolls</div>").is_err());
}
