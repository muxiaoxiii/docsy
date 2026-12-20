# Vendored PdfCraft (Primary Pure-Rust PDF Backend)

- Source: [storytold/pdfcraft](https://github.com/storytold/pdfcraft)
- Upstream Version: v0.21.1 (+ post-v0.21.1 `hayro-syntax` patches; see `VENDOR.md`)
- Upstream Commit: `b503b2e62dfeec5598f344e4e287d9c9cbdb34fa`
- License: MIT OR Apache-2.0 (see `LICENSE-MIT`, `LICENSE-APACHE`, and `NOTICE`)
- Selected Crates:
  - `cos` (0.21.1): Core PDF object model with tolerant parsing and copy-on-write edits.
  - `crypt` (0.21.1): PDF standard security handler (RC4 / AES).
  - `filters` (0.21.1): Stream filters, CCITT and JBIG2 decoding.
  - `content` (0.21.1): Content stream operations.
  - `organize` (0.21.1): Page combinations, extraction, boxes, and document structure.
  - `hayro-syntax` (0.7.2) and `hayro-jbig2` (0.3): Upstream vendored syntax and image decoders.
- Intentionally excluded:
  - `render` / `ui-egui` (no UI bloat)
  - `ocr` (no OCR engine bloat)
  - `js` / `xfa` / `sign` (no JS or signature engines)
  - `engine` / `apps` (standalone CLI/web applications)
