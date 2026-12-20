# PdfCraft Vendored Dependency

This directory contains vendored crates from `storytold/pdfcraft`.

- **Upstream Repository**: https://github.com/storytold/pdfcraft
- **Upstream Version**: `v0.21.1` (+ post-`v0.21.1` `hayro-syntax` safety patches `b06bedefa`, `50ed2e55d`)
- **Upstream Commit**: `b503b2e62dfeec5598f344e4e287d9c9cbdb34fa`
- **Upstream License**: Dual licensed under `MIT` OR `Apache-2.0` (see `LICENSE-MIT` and `LICENSE-APACHE`)
- **Upstream Notice**: see `NOTICE`

## Vendored Crates

- `crates/cos`: PDF COS-level object parsing, document manipulation, serialization, and stream decoding.
- `crates/crypt`: Standard PDF security handler implementation (RC4 40/128-bit, AES-128, AES-256 R5/R6).
- `crates/filters`: PDF stream filters (Flate, LZW, predictors, ASCII85, ASCIIHex, RunLength, CCITT Group 3/4, JBIG2).
- `crates/content`: Content stream decoding and operator parsing.
- `crates/organize`: Document combining, page extraction/importing, bookmarks, and structural manipulation.
- `vendor/hayro-syntax`: Low-level PDF syntax reader vendored from upstream.
- `vendor/hayro-jbig2`: Pure-Rust memory-safe JBIG2 decoder vendored from upstream.

## Local Patches Applied for Docsy

1. **Public Page-Tree Walk (`crates/organize/src/lib.rs`)**:
   - Exposed `pub fn walk(doc: &Document)` for Docsy's page geometry extraction and layout traversal.

2. **Form Appearance State Preservation in Combiner (`crates/organize/src/import/fields.rs`)**:
   - Updated `register_fields` to preserve source document `/AcroForm << ... /NeedAppearances true >>` flag during page import and document combining, preventing silent baking of stale form appearances.

3. **Resource Protection During Unused XObject Pruning (`crates/organize/src/prune.rs`)**:
   - Protects `Pattern`, `ExtGState`, `Shading`, and annotation appearances without following annotations back to the page tree.
   - Handles empty or absent `/Contents` and follows up to 48 nested form XObjects before falling back to retaining the resources.

4. **CCITT Encoder Line Width Conversion (`crates/filters/src/ccitt.rs`)**:
   - Cast line width to `u32` for `encoder.encode_line`.

5. **Standalone Crate Manifests and Minimal Distribution**:
   - Replaced upstream workspace inheritance with explicit crate versions and path dependencies.
   - Kept the minimal Docsy README and prior NOTICE attributions; excluded unrelated applications, assets and other vendored crates.
   - Added `crates/organize/examples/docsy_probe.rs` for local backend verification.

6. **Page Extraction and Lossless Optimization**:
   - Page import remaps references to selected pages and drops references to the source page and structure trees (`crates/organize/src/import/copy.rs`).
   - Lossless optimization uses the exported XObject pruner, recompresses Flate streams while retaining predictors, and rewrites trailer references when deduplicating resources (`crates/cos/src/object.rs`, `crates/organize/src/dedupe.rs`).

7. **Hardened Resource Pruning & Form Field Registration (v1.5.0 Zero-Trust Audit)**:
   - `crates/organize/src/prune.rs`: resolves indirect `/Subtype`, conservatively distrusts unscoped SMask/Tiling Pattern without `/Resources`, and protects `/AcroForm /DR` and Widget `/MK` icon XObjects.
   - `crates/organize/src/import/fields.rs`: preserves `/DA`, `/Q`, and deep-copies `/DR` into merged AcroForms.

*(Note: `v0.21.1` includes upstream fixes for shared `cos` stream-clone caching, bounded `xref`-stream chains, and form `NeedAppearances` / `unread` resource handling; Docsy also backports commits `b06bedefa` and `50ed2e55d` on `vendor/hayro-syntax` so lone `+`/`-` sign tokens in dictionaries/arrays never panic. Upstream `v0.22+` extracted `cos`/`crypt`/`filters`/`content` into external `craft-pdf`, so future upgrades require migrating the local patches above onto `craft-pdf`.)*

## Docsy extraction regression checks

The local organize patch tracks font usage across all selected pages and writes inline Form XObject resources back under the stream's Resources dictionary. Preserve the conservative handling of damaged streams, Type 3 fonts, annotations and interactive forms. When replacing the backend, run the application-level test `extraction_collects_shared_fonts_and_inline_form_images_without_losing_drawn_resources` and verify actual object retention on single-page and multi-page output.
