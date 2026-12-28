# Store List Helper

Combine store orders into printable A4 lists, a PDF or an Excel workbook.
Runs offline on 64-bit Windows. No Excel installation required.

| Order sheet | A4 print preview |
| --- | --- |
| ![Quantities and specials for a sample store](docs/order-sheet.jpg) | ![Sample store totals and the Inside list](docs/print-preview.jpg) |

## Technical overview

Store List Helper is a portable desktop app written in Rust. It uses egui
for the interface and SQLite for local storage. On scanned forms, Windows
OCR reads printed text and a built-in model estimates handwritten quantities.

## Get started

Extract the ZIP to a writable folder and run `StoreListHelper.exe`.
Try the sample orders or choose **Set up from Excel** to import your catalogue.

For manual setup, choose **New day** and tick the option to remove the sample
stores, products and lists. Start the day and add your own in **Catalogue**.

Open [**List Manager**](docs/guide.md#list-manager) from Import or Catalogue.
Put a product on several packing lists and choose which lists feed each
totals sheet. The app counts each product once per totals sheet.

Specials are separate by default. In **Catalogue → Stores**, assign stores
to the same [**Specials group**](docs/guide.md#sharing-specials) to share
special ticks while keeping quantities separate.

## Daily orders

1. In **Import**, add one order per store. Drop in [Excel, email, text, PDF
   or image files](docs/guide.md#input-formats), paste text with `Ctrl+V` or
   enter quantities manually.
2. In **Scan & fix**, select the store and check products, quantities and
   specials against the original. If the scanner misses the columns, choose
   **Review page → Select columns**, click **Product** and **Order** on the
   page, then **Scan again**. Check the preview before choosing **Use scan**.
   You can also enter quantities beside the page.
   Review the totals and tick any required check before choosing
   **Apply store order**. If an order already exists,
   **Replace store order…** asks you to confirm the full replacement.
3. In [**Print & output**](docs/guide.md#3-print--output), choose **Print lists**,
   **Export PDF**, **Email PDF** or **Export Excel**. The PDF keeps the A4
   print layout. You choose the recipients and send from your email app.

**New day** saves the current orders in **History** and keeps your catalogue.

## Updates

Select the **version number** at the bottom right to
[check for updates](docs/guide.md#updates) or turn off daily checks.
When **Update available** appears, review the notes and choose **Download
and restart** when convenient. Update checks contact GitHub without
sharing orders. You can prepare, print and export your lists offline.

## Backups

The app saves orders and scans in `data/` without encryption. Keep this folder
private. Choose **History → Back up now** and copy the backup to another drive.

## AI disclaimer

AI tools helped write the code and documentation. The app can
misread handwriting, so check scanned quantities against the original order.

[Full guide](docs/guide.md) · [Build from source](docs/guide.md#development) · [MIT licence](LICENSE)
