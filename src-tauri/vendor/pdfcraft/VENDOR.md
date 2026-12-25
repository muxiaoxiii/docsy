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

8. **Selective Upstream Bugfix Backport (`2d980e2cb`, #8009)**:
   - `crates/organize/src/outline.rs`: `outline_root` verifies the referenced `/Outlines` object is actually a `Dict`, so malformed catalogs pointing `/Outlines` at `null`/array/free entries create a fresh outline root instead of failing `add_bookmark`.

9. **Batch 2 Hardening & Correctness Patches (v1.5.2 Zero-Trust Audit)**:
   - `crates/organize/src/import/combine.rs` (`E2-36`): run `dedupe_resources` after `finish_page_labels`, `add_outline`, and `set_attachments` so direct FileSpec `/EF` refs are rewritten before duplicate embedded streams are freed.
   - `crates/content/src/lib.rs` + `crates/cos/src/parser.rs` (`E2-37`): enforce a linear `O(N)` rescan budget on unclosed `[`/`<<`/`<` tokens in content streams and propagate `MAX_DEPTH` errors inside arrays and dicts.
   - `crates/cos/src/{security,writer,document/open}.rs` + `crates/organize/src/import/copy.rs` (`E2-38`, `E2-82`): strip `/Filter /Crypt` & `/DecodeParms` on `remove_encryption()` saves and when copying decrypted streams from encrypted sources; honor `/StmF`/`/StrF` crypt filter lengths before falling back to `/StdCF`.
   - `crates/organize/src/import/fields.rs` (`E2-39`): merge `/AcroForm /DR` resource subdicts across multiple combined form PDFs instead of keeping only the first document's `/DR`.
   - `crates/organize/src/prune.rs` (`E2-40`): join multiple `/Contents` streams with `\n` instead of space so a trailing `% comment` never comments out operators in the next stream.
   - `crates/organize/src/pdfx.rs` (`E2-41`): enforce an aggregate 16 MiB decode budget across `/OutputIntents` and compare compact 128-bit profile fingerprints instead of retaining raw ICC profile bytes in RAM.
   - `crates/cos/src/object.rs` (`E2-67`): skip `/Type /Metadata` XMP streams in `recompress_flate`.
   - `crates/organize/src/import/{copy,carry}.rs` (`E2-68`, `E2-69`): resolve/sanitize indirect elements in `/Dest` and outline `/C`/`/Title`/`/F`, remove malformed non-dict `/A`, propagate `ocgs`/`fields` from non-GoTo actions, and call `outline::recount` at the end of `add_outline`.
   - `crates/cos/src/document/{open,reader}.rs` (`E2-70`, `E2-71`): clear stale authentication before `reconstruct`, re-index encrypted `ObjStm` members after post-reconstruction authentication, and retry hybrid `/XRefStm` relative to `header_offset`.
   - `crates/organize/src/dedupe.rs` (`E2-83`): pin mapped objects referenced by any object whose `set_existing` rewrite fails so referenced targets are never freed.

## Selective Upstream Follow Policy

Docsy pins `storytold/pdfcraft` at `v0.21.1` (plus targeted backports `b06bedefa`, `50ed2e55d`, `2d980e2cb`) and **does not** track major upstream restructures (e.g. `v0.22+` extraction into external `storytold/craft-libs` `craft-pdf`).
- Only monitor and selectively backport bug/security fixes that affect Docsy's actual call surface (`cos` open/write/crypt, `organize` `walk`/`page_count`/`Combiner`/`extract_pages`/`prune_unused_xobjects`/`dedupe_resources`/`add_bookmark`/`bookmarks`/`info`, `filters`, `hayro-syntax`).
- Do not upgrade to a new major/restructured upstream snapshot unless a concrete Docsy-relevant bug requires it or Docsy explicitly adopts new upstream capabilities.

## Docsy extraction regression checks

The local organize patch tracks font usage across all selected pages and writes inline Form XObject resources back under the stream's Resources dictionary. Preserve the conservative handling of damaged streams, Type 3 fonts, annotations and interactive forms. When replacing the backend, run the application-level test `extraction_collects_shared_fonts_and_inline_form_images_without_losing_drawn_resources` and verify actual object retention on single-page and multi-page output.
