# Store List Helper guide

## First use

Extract the ZIP into a writable folder and run `StoreListHelper.exe`. The
fictional example is ready to print. For your own catalogue, choose **Set up
from Excel** or use **New day** and select the option to remove the sample
stores, products and lists. Add or edit entries in **Catalogue**.

**Set up once.** The app saves the catalogue beside the executable. Keep
the whole folder together. You can move the original Excel template elsewhere.
For each new delivery, click **New day**, choose **Today**, **Tomorrow** or
type a date or name, then **Start new day**. This returns to **1 · Import**
with an empty order, ready for just the new order files.

Scanning uses Windows PDF rendering and local Windows text recognition.
If English OCR is missing, select the columns to scan just the quantities
and match products yourself, or enter orders beside the page.
Install English OCR in Windows language options for automatic recognition.
A small handwriting model is built into the executable. You do not
need Python, a GPU for recognition or a separate model download. Test a few
real orders and your printer before using the results for production.

## 1. Import

- Drop files into the window or use **Import → Open files** (Ctrl+O).
  Save email attachments to the PC before importing.
  Each order file represents one store's complete order.
- For an order in the email body, copy the text and press **Ctrl+V** anywhere
  on the Import screen. Or click **Paste email text**. Edit the text if needed,
  check the line and pack counts, then click **Add order**. Cancel leaves
  the queue unchanged. Only the parsed order is saved.
- On first setup you can select the template with several orders. Check the
  store and product counts before choosing **Use template**. The app ignores
  workbook quantities and leaves the source files alone. An identical
  catalogue is skipped on later imports. Opening a different template
  prompts you before replacing the catalogue and saved matches.
- Choose **Review** next to a file. The queue and edits are saved locally.
  Cancelling an import discards the whole batch after the current operation.
  Read any file errors. A failed file is excluded from the queue.

## 2. Scan & fix

Choose a store for each file. A filename can suggest a store. The delivery
label is shared across stores in the current run.

**If the scanner misses the columns**, click the numbered **Review page**
button. Other pages keep their recognised lines.

1. Choose **Select columns**. Rotate the page upright before selecting.
   Click the **Product** column on the page, then **Order**. Leave out
   **Need**. If there is a special flag, choose **Special** and click it.
2. Check the highlighted rows. Tick **Skip first row (headings)** only if
   the first highlighted row is a heading. If the lines are missing or
   wrong, choose **Product** and drag a box from the first product to
   the last, excluding headings. Drag across the width of **Order**.
   Enter or correct **Rows** to match the number of product rows.
3. Use **+ Group** for each additional set of columns. Choose **Scan again**.
   Check the original cells beside the readings. Click a result to find it
   on the page. Amber cells need a quantity. Grey cells will be skipped.
4. Choose **Adjust columns** to try again or **Back to entry** to discard
   the preview. **Use scan** adds just the selected groups to **Scan & fix**.
   It keeps any entries you typed, so check for duplicates. Verify pack
   sizes and codes against the page, as only selected fields are read.

**To enter the page by hand**, stay in **Review page** or choose
**Back to entry**. Reopen an unfinished page from **View source** or
a **Manual entry** link.

1. Use **Rotate**, **+** or **Fit width** to read the page. Find each
   product in the catalogue beside it. Enter the **Order** quantity and
   tick **Special** where needed. Leave unordered products blank.
2. Press Enter to move down. Clear a quantity to remove that entry.
   Use **Entered only** to check your work. The app saves edits as you
   type, so you can close the page and finish later.
3. Choose **Finish page**, or **No orders on this page** for a blank or
   non-order page. The next unfinished page opens automatically.
   Editing a manual line reopens its page for review. The app requires at
   least one included order line before you can apply a file.

Use **Needs review** (or **Lines to check**) to find missing products,
conflicting matches and unreadable quantities. Click the count beside
**Back to import** to clear the search and jump to the first unresolved line.

If the app suggests a product, check the name and pack size, then click
**Use once** to accept it for that line. Suggestions need your confirmation.
Click the product name to search, choose another product, add a catalogue
entry or remember the match. Choose the scope **before** clicking a name
in the picker.

| Choice | When the match is used |
| --- | --- |
| **Once** | This line only. This is the default. |
| **This store** | Future orders for the store you assign to this file. |
| **All stores** | Future orders for any store. A store-specific rule takes priority. |

The app saves rules when you apply or replace the order. Reuse requires the same
incoming name, code and size, ignoring case and extra spaces. A reused code
alone never assigns a product. Exact names can fill automatically. Use
**Catalogue → Saved matches** to change or forget a rule.

- Excel cells and email line numbers appear beside the source item. For
  scans, compare the original item, Special field when present, and Order
  cell with the proposed values. Click a crop or **View source** to zoom.
  Click an outlined Order cell on the page to return to its row.
- When importing a scan, the app rereads individual product names on marked
  lines without an exact catalogue name. Hover over the source text to see
  a different second reading when available. Saved rules still use the
  original reading.
- **OCR can be wrong, including on clear-looking writing.** Check every
  quantity and name. Enter a number for each question mark or choose
  **Skip**. Inspect **Blanks & dashes** for missed marks. Uncheck Skip to
  recover one. Compare the page with the table for missing rows. Use manual
  entry for missing items or unsupported layouts.
- **Order** supplies the quantity even when **Need** appears first.
  **On special** puts the entire quantity in the special column. Each pack
  counts once. Check the special flag manually for email and text orders.
  If a scan's mark is unclear, set the flag and choose **Verify flag**.
- Enter moves down and Shift+Enter moves up through editable quantities.
  Imported quantities must be whole numbers from 1 to 9999. To exclude a
  line, choose **Skip**. For duplicate products, choose separate products
  or verify the combined quantity before entering it once and skipping the
  other line.
- Check the store and totals at the bottom. They cover the entire order,
  even when a search or filter hides lines. The top shows the original
  estimate or manual review progress. Skipped lines exclude blank scan cells.
- Review any warnings. For scans, tick **Checked against scan** beside
  **Apply store order**. Editing a scanned line or changing stores clears
  the tick. Check the order again before applying.
- If the store already has an order, **Replace store order…** asks you to
  confirm before replacing the entire order, including manual changes.
  Finish or remove all waiting files before printing.

Once the queue is empty, use the order sheet for phone orders, additional
products or final adjustments. A blank or zero clears a manual quantity.

## Sharing specials

By default, **On special** applies to one product at one store. The totals
sheet adds up the special quantities across stores.

1. Open **Catalogue → Stores**. In the first store’s **Specials group**
   menu, enter a name such as **Coast** and choose **Create**.
2. Select **Coast** for the other stores that share those specials. Leave
   independent stores on **This store only** or create another group.
3. Choose **Save catalogue**. If any member already has a product on
   special, saving marks that product for all members that ordered it.
   Check the number of affected lines before saving.

Each store keeps its own quantities. On the order sheet, ticking or
unticking a product updates the whole group. A store that orders it later
inherits the tick while another member still has it on special. Clearing
a quantity removes only that store’s order for the product.

In **Scan & fix**, check the group name, members and ticks. An unmarked
line inherits a group special. Untick it to clear that special for the
group. Changes take effect when you apply the order. Skipped lines leave
other stores unchanged. If a shared tick changes after you checked an
unclear mark, **Verify flag** appears again.

To stop sharing, choose **This store only** and save. Existing ticks stay
in place. **New day** keeps the groups and clears the day’s orders and ticks.

## List Manager

Open **List Manager** from Import or **Catalogue**. Pick a list on the left
to rename it or use **Up** and **Down** to change the print order.

- **+ Packing list** shows one column per store. Name the list and tick
  products, or search and choose **Add all shown**. Turn on **Short** for a
  blank column to mark shortages by hand. **On this list** shows just its
  members. One product can belong to several lists and shares one order
  quantity per store across them.
- **Special marker** sets the label after a special quantity on each
  packing list. Four packs on special appear as 4 *SP* by default.
  Tick or clear **Italic** and **Bold** to style just the marker in the
  preview and printout. The quantity stays regular. Use 1–4 letters or
  the symbols `*`, `#`, `!` and `+`. Enter `S` to use the old label.
  Tick **Yellow highlight** to colour the entire cell behind the quantity
  and marker on this packing list. The option is off by default.
- **+ Totals list** starts with all current packing lists selected. Choose
  one or more sources and keep any combination of **Regular (Quantity)**,
  **On Special** and **Total**. A special goes entirely into On Special.
  Total adds regular and special. A product on two selected lists appears
  and counts once. Select newly created sources here to include them.
- In **Products**, open a product’s list menu to tick several lists or use
  **Only** to move it to one. Before removing a packing list, give its
  products and any totals that depend on it another list. Keep at least
  one packing list.

Choose **Save catalogue** to keep the changes or **Cancel** to discard them.
**New day** keeps your lists. Past days keep the lists they had when saved.

## 3. Print & output

You can preview the layout while files await review. Only applied orders
appear. Finish **Scan & fix** before printing or exporting. Check the
delivery label and store totals. Click a store to edit its order.

In the original Excel template, **Master** totals **Inside** quantities
across stores and **Backroom** includes a **Short** column. You can change
all three lists in [List Manager](#list-manager).

- Select a tab or choose a list from the menu. Set **Fit to one A4 page**
  and **Product columns**.
  The default, **Auto**, uses one or two columns based on the visible
  products and stores. Read down the left column, then down the right.
  Page totals cover both columns. If a packing list abbreviates store
  names, a key below the grid shows the full names.
- Tick **Hide page totals** to remove the totals row from this list’s
  printouts and Excel report tab. Product totals stay visible. The app
  remembers each list’s layout across restarts and **New day** and
  uses it for reprints from History.
- Click **Enlarge** to check the type size. Clear **Fit to one A4 page**
  for up to 34 rows per product column (35 with page totals hidden) and
  six stores per page. Very long or wide lists continue on extra pages
  even with fitting on. Check the page count before printing.
- **Hide unordered products** and **Hide empty stores** apply to all
  lists, including PDF and Excel exports.

### Print, save or email a PDF

Choose an action, then tick the lists you need. You can switch between
printing, saving and email without losing your selection.

- **Print lists** (Ctrl+P) opens the list chooser. Select **Choose printer**.
- **Export PDF** saves the selected lists in one file. Choose **Save as**
  and pick a folder. To print on another computer, open the PDF and choose
  **A4**, **Portrait** and **Actual size** (100%).
- **Email PDF** opens a new message in your default Windows desktop mail
  app. To use classic Outlook, set it as your default mail app.
  Choose **Create email**, check the attached PDF, add the recipients and
  send it yourself. The subject includes the delivery label if you entered
  one. For webmail, save the PDF and attach it manually.

Both PDF options use **Microsoft Print to PDF** on the computer creating
the file. They keep the same page breaks, totals, special markers and
highlighting as the print preview. The recipient only needs a PDF reader.
If the mail app cannot open, choose **Save PDF** to keep the same file.

### Excel

**Export Excel** writes a new `.xlsx` snapshot with numeric values. Both
filters apply. The report tabs use the selected A4 layouts. If stores span
multiple page widths, Excel uses one product column so the product names
can repeat on every page. Excel handles page breaks and scaling. Select
just the report tabs to print them without the separate store tabs.
Packing tabs keep the marker plain in numeric cells so you can still add
the quantities. The print footer shows the chosen marker style. Store
tabs keep regular and special quantities in separate columns.
The workbook has no macros or live formulas. A hidden **_List Manager**
sheet remembers the exported catalogue, specials groups, special markers,
list memberships and column choices, including original names if Excel
required shorter tabs. To reuse the full catalogue, turn both filters off
before exporting and keep the sheets intact.
Re-importing the workbook sets up lists and products without importing orders.
Filtered exports include only the selected products and stores.

## Input formats

| File | Expected layout |
| --- | --- |
| Excel template, `.xlsx` or `.xlsm` | One tab per store beginning with Product, Quantity, On Special. Each store has the same products. The first store sets the order. Name each packing tab `<name> List` with a Product heading. Include every product on at least one packing tab and at most once per tab. A final Short heading enables the blank column. Master List is reserved. The classic Inside List and Backroom List pair keeps its original settings. Other templates start with a Master covering all packing lists. |
| Excel order | One worksheet with horizontal blocks of product, Size, Code, weight, Special, Need and Order. The final pair may be swapped. Save calculated formula results first. The reader uses saved values and never runs macros. |
| Email `.eml`, UTF-8 `.txt`, pasted text | A single plain-text body with one item per line, such as `3 x Oat loaf` or `2 x Paper bags (B12, box)`. Prose is ignored. A footer like `Total: 2 lines, 5 packs` is checked against positive lines. Conflicting delivery days trigger a warning. |
| Text PDF | A selectable-text list following the same quantity × item format on each page. Check the extracted lines against the PDF. |
| Scanned PDF, PNG or JPEG | Automatic reading works best on tables with regular rows and English headings. Each block needs an **Order** heading and a product column identified by its heading or the adjacent **Size** column. You can select columns yourself or enter quantities on pages the scanner cannot read. |

The scanner can straighten rotated or slightly skewed pages, follow bowed
columns and compensate for some shadows and faded lines. A continuation
can shift or change size slightly. Repeat the headings on a form with
equal-width columns so the scanner can tell which way up it is. If the
scanner estimates a grid line, check the product and quantity on either
side of the gap.

If the app cannot find the columns, the page stays in **Scan & fix**.
On very small images, **Select columns** can still flag marks for review.
If a cell lacks enough detail, enter its quantity yourself. Check skipped
rows too.
To improve automatic reading, scan the whole page flat at a higher resolution.
Keep the outside borders and headings visible, with **Need** and **Order**
clearly separated. Only **Order** supplies quantities.
Recognition is experimental. Check all quantities and skipped rows against
the original. Free-form notes, corrections and photos taken at an angle
remain unreliable.

Select up to 32 files at a time, up to 16 MB each. Plain or pasted text is
limited to 1 MB. Each order can contain up to 2,000 lines including skipped
scan cells. PDFs can have up to 10 pages. Saved scan previews in the queue
are limited to 32 MB in total. Damaged images, locked PDFs and pages that
Windows cannot display can still prevent a file from importing.

## History, backups and privacy

The app saves the current run, catalogue, matching rules, pending files,
print layouts and history to `data/workspace.db` next to the program. Reviews contain filenames,
parsed lines and compressed images of scanned pages. Treat the **whole data
folder as private**. The files are local and unencrypted. Keep the original
distribution ZIP separate from your working copy.

- **New day** saves current orders together with unfinished reviews in
  **History → Past days**. An empty day creates no history entry. Stores,
  products, lists and saved matches carry forward. Pending files stay with the old
  day. The optional delivery label appears on lists and is searchable.
- Choose **View** to check previous quantities without changing the active
  day. **Print or export** lets you print, save or email completed lists
  with all stores and products. To finish a waiting import from a previous
  day, choose **Restore**.
  Confirming a restore replaces the active workspace, including pending
  reviews, catalogue and saved matches.
- **History → Other saves** holds the previous workspace before a store order
  or catalogue is replaced, a saved catalogue is edited or an earlier copy
  is restored. Restoring a copy also restores the list definitions it used.
- **History → Back up now** creates a verified database copy in
  `data/backups/`. Copy backups to another drive for protection against
  loss of the PC. To restore, place the copy in that folder, choose
  **History → Backups → Refresh**, then select the copy and confirm. This
  restores the active order and keeps the current history and print layouts.
- Close the app before moving it and copy the whole folder together.
  If the working database is damaged, open a fresh copy of the app in a
  separate folder and restore a known good backup there.

## Updates

Click the version number at the bottom right to check for updates or
change **Automatically check once a day**. This setting and the time of
the last automatic check are stored in `data/updates.json`. When enabled,
the app asks GitHub for the latest stable release in the background. GitHub
receives a normal HTTPS request. Update checks exclude orders, scans and filenames.
You can work offline and retry a failed check later.

Select **Update available** to read the release notes. Finish any import,
resolve any save errors and close other copies before choosing **Download
and restart**. You can cancel during download. The app checks the package
signature, closes the editor, creates a verified database backup under
`data/backups/`, replaces only the program files and restarts.

If installation is interrupted, close the app and keep the whole folder.
The previous program files are in a `previous-<version>-…` folder alongside
the app. If you need to recover an earlier version, copy those files to a
separate folder and put a copy of the matching pre-update database backup
there as `data/workspace.db`. Keep the current database safe. Older versions
may be unable to open a database upgraded by a newer release.

## Development

Use stable Rust for Windows x64 MSVC, Visual Studio C++ build tools and the
Windows SDK. The UI uses egui with OpenGL, bundled SQLite and native Windows
printing. Run from the repository root.

```powershell
cargo run --release --locked
cargo fmt --all --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
cargo test --release --locked windows_pdf_ -- --ignored
cargo test --release --locked microsoft_print_to_pdf -- --ignored --nocapture
cargo test --release --locked sample_workbook -- --ignored
./scripts/package.ps1
cargo test --release --locked packaged_zip_matches_updater -- --ignored
```

The optional Windows tests use local English OCR and **Microsoft Print to
PDF**. The printing tests use only that virtual printer and simulate the
email app. The workbook test writes a fictional workbook in `target/`.
Packaging builds a portable folder and an unsigned ZIP under `dist/` from
an explicit list of files.
The release workflow signs the ZIP and attaches it to a GitHub draft.

`assets/digits.bin` contains model weights trained solely on synthetic pen
strokes. To regenerate them, run `python scripts/train-digits.py` from the
repository root with NumPy and Pillow available. Rebuild and rerun the scan
tests after changing the weights. Keep private examples in the ignored
`example-lists/` folder and use fictional fixtures in tests.
