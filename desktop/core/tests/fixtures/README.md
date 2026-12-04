# Desktop reader fixtures

These small synthetic publications run offline and are suitable for redistribution. The Rust fixture tests embed the files at compile time, so a missing fixture fails the build. The web tests use PDF.js to check the PDF contents and errors.

| File | Coverage |
|---|---|
| `epub2-ncx-only.epub`, `epub3.epub` | Reflowable publications with NCX and EPUB 3 navigation |
| `fixed-layout.epub` | Three pre-paginated pages with viewport and spread metadata |
| `scripted.epub` | Local script, image, stylesheet and fragment link, plus an image and link on the reserved `.invalid` domain |
| `field-guide.pdf` | Selectable text and a nested outline |
| `rotated-scan.pdf` | Image-only pages with JPEG 2000, rotation, crop and user-unit scaling |
| [locked.pdf](../../../spike/pdf/testdata/locked.pdf) | Existing encrypted PDF with the test password `fixture` |
| `nested.cbz`, `ordinary.cbr`, `solid.cbr` | Nested pages `2` and `10`, `ComicInfo.xml`, manga direction, and non-solid and solid RAR5 |
| `low-limit.cbz` | Nine small 65 × 65 pages. It can exercise entry-count and image-size limits with a test cap of eight entries or 4,096 pixels, respectively. |

The malformed-input tests create truncated copies and plain-text files with book extensions in memory or in a temporary profile. The PDF signature check runs in Rust. Truncated PDF parsing runs in PDF.js.

To regenerate the files, run `python3 desktop/core/tests/fixtures/generate.py` from the project root with Pillow (including JPEG 2000) and the `rar` CLI installed. The generator uses the existing sample-library EPUB and PDF writers and the PDF spike's scanned-page generator. Running the tests requires only the checked-in files and the normal Rust and web test dependencies.
