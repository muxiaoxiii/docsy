---
name: docsy-cli
description: Use the standalone `docsy-cli` binary to process PDFs, slice web/long screenshots into paginated A4 PDFs, build legal evidence packages and catalogs, convert Markdown/Word/HTML/PDF text layers, fill/batch-render `.docsytpl` Word templates, extract/deduplicate video frames, and arrange evidence photos into A4 grids. Always invoke with `--json` for structured machine output.
---

# Docsy CLI (`docsy-cli`) AI Agent Skill

`docsy-cli` exposes every core engine of **Docsy** directly from the command line without launching the desktop GUI. It shares the exact underlying Rust library (`docsy_lib`), produces deterministic file outputs, and returns structured JSON when invoked with `--json`.

## 1. Discovery & Environment Check

Before invoking commands in a new environment:

```bash
# Locate binary (POSIX)
DOCSY_CLI="$(command -v docsy-cli || echo "$HOME/.local/bin/docsy-cli")"

# Inspect live capabilities catalog (complete subcommand index)
"$DOCSY_CLI" capabilities --json

# Check optional external tools (qpdf, ffmpeg, poppler, libreoffice, word, wps, doc2x)
"$DOCSY_CLI" tools check --json
```

**Output Contract (`--json`)**:
- Success (`exit 0`): `{"ok": true, "version": "<ver>", "command": "<cmd>", "data": { ... }}`
- Runtime error (`exit 1`): `{"ok": false, "version": "<ver>", "command": "<cmd>", "error": "<reason>"}`
- Argument/usage error (`exit 2`): `{"ok": false, "version": "<ver>", "command": "<cmd>", "error": "<usage error>"}`

> Always pass `--json` when calling `docsy-cli` programmatically so stdout is a single JSON object.

## 2. Pure-Native vs External-Tool Features

- **100% Native (No external binary required)**:
  - `pdf long-slice` (vector Form XObject slicing for PDFs + smart-cut raster slicing for long images), `pdf long-slice-meta`
  - `pdf crop`, `pdf split`, `pdf bookmarks`, `pdf anti-copy`, `pdf image-to-pdf`
  - `md convert`, `md from-text` (`legal`仿宋 / `classic`宋体 / `professional` / `editorial` / `vibrant` / `compact` DOCX, HTML, DOCX→MD)
  - `evidence catalog`, `evidence detect-hf`, `evidence suggest-split`
  - `template list|inspect|render|export-xlsx|validate-batch|batch-render|save`
  - `image analyze`, `image layout`
  - `pdf merge` / `pdf extract` on standard PDFs (`PdfCraft` native backend)
- **Optional External Tools**:
  - Complex/encrypted PDFs (`pdf unlock`, `pdf compress`, `pdf optimize`, `qpdf` fallback): `qpdf`
  - `pdf render-preview`, `pdf long-slice` fallback rendering on complex PDFs: `poppler` (`pdftoppm`)
  - `md pdf-to-md`: `poppler` (`pdftotext`)
  - `video probe|extract`: `ffmpeg` / `ffprobe` (`video select-frames` itself runs purely in Rust on image folders)
  - `pdf word-to-pdf`, legacy `.doc` conversion: LibreOffice / Word / WPS or `doc2x`

## 3. Command Reference & Recipes

### 3.1 Web Capture / Long-Image A4 Slicer (`pdf long-slice`)

Ideal after saving a continuous web PDF from the `docsy-web-capture` Chrome/Vivaldi extension or a long mobile screenshot:

```bash
# Vector-preserving A4 slicing with automatic web metadata (title, URL, capture date)
docsy-cli --json pdf long-slice ./article-capture.pdf \
  --quality balanced \
  --pdf-mode vector \
  --auto-meta \
  --header-title "{title}" \
  --footer-text "{url}" \
  --output-dir ./out

# Inspect embedded `/DocsyMeta` or `.docsy-capture.json` sidecar first
docsy-cli --json pdf long-slice-meta ./article-capture.pdf
```

Key flags:
- `--quality balanced|print|compact|lossless` (`balanced` = 200 DPI JPEG recommended)
- `--pdf-mode vector|raster` (`vector` preserves selectable PDF text & crisp tables)
- `--orientation portrait|landscape`, `--margin-mm 5`, `--width-mode fit|phone|custom` (`--custom-width 60`), `--alignment center|left|right`
- Header/footer placeholders: `{filename}`, `{title}`, `{url}`, `{date}`, plus `{page}` / `{total}` / `{range}` in `--footer-style`

### 3.2 Core PDF Tools (`pdf`)

```bash
# Unified PDF inspection (pages, encrypted, bookmarks, signatures, antiCopy, captureMeta)
docsy-cli --json pdf inspect ./doc.pdf

# Merge PDFs (or mixed .docx/.doc/.pdf) with optional duplex even-page padding
docsy-cli --json pdf merge ./a.pdf ./b.pdf --output ./merged.pdf --duplex

# Extract specific 1-based page ranges
docsy-cli --json pdf extract ./merged.pdf --pages "1,3-5,9" --output ./subset.pdf

# Split into named PDFs (`name=start-end;...`)
docsy-cli --json pdf split ./merged.pdf --ranges "起诉状=1-3;证据一=4-8" --output-dir ./splits --remove-blank

# Crop normalized box ratios (0..1 from top-left), optionally downsampling high-DPI raster images
docsy-cli --json pdf crop ./doc.pdf --left 0.05 --top 0.08 --right 0.95 --bottom 0.92 --pages "1-4" --target-ppi 150 --output-dir ./out

# Compress / lossless optimize / unlock / anti-copy / bookmarks / image-to-pdf
docsy-cli --json pdf compress ./doc.pdf --level 2 --output-dir ./out
docsy-cli --json pdf optimize ./doc.pdf --output-dir ./out
docsy-cli --json pdf unlock ./locked.pdf
docsy-cli --json pdf anti-copy ./doc.pdf --detect
docsy-cli --json pdf anti-copy ./doc.pdf --output ./protected.pdf --method cmap_scramble
docsy-cli --json pdf bookmarks ./doc.pdf --remove
docsy-cli --json pdf image-to-pdf ./p1.jpg ./p2.png --rows 2 --cols 1 --output-dir ./out
docsy-cli --json pdf render-preview ./doc.pdf --page 1 --dpi 150 --output ./page1.png
```

### 3.3 Markdown & Office Conversion (`md`)

```bash
# Convert Markdown text (or pipe via --stdin) into Legal-style (仿宋) Word document
docsy-cli --json md from-text --text "# 法律意见书\n\n正文内容……" \
  --format docx --style legal --file-stem 法律意见书 --output-dir ./out

# Convert .md / .docx / .doc / .html files
docsy-cli --json md convert ./notes.md --format docx --style professional --output-dir ./out
docsy-cli --json md convert ./contract.docx --format md --output-dir ./out

# Extract PDF text layer (1-based closed page range) into Markdown
docsy-cli --json md pdf-to-md ./brief.pdf --start-page 1 --end-page 10 --output-dir ./out
```

Available `--style` presets for Markdown -> DOCX:
`legal` (default, 仿宋 + legal hierarchy), `classic` (宋体), `professional`, `editorial`, `vibrant`, `compact`.

### 3.4 Legal Evidence Workflow (`evidence`)

```bash
# 1. Scan an evidence directory tree
docsy-cli --json evidence scan ./evidence-folder

# 2. Build grouped PDFs / apply header-footer rules via JSON payload
docsy-cli --json evidence build --args-json @./build-groups.json
docsy-cli --json evidence apply-rules --args-json @./apply-rules.json

# 3. Detect headers/footers or suggest split boundaries on merged PDF
docsy-cli --json evidence detect-hf ./merged-evidence.pdf
docsy-cli --json evidence suggest-split ./merged-evidence.pdf

# 4. Generate Word evidence catalog (仿宋/黑体 table)
docsy-cli --json evidence catalog --output ./证据目录.docx \
  --rows-json '[{"number":"1","name":"民事起诉状","pageRange":"1-4"},{"number":"2","name":"借款合同","pageRange":"5-10"}]'
```

### 3.5 Word Templates (`.docsytpl`) (`template`)

```bash
docsy-cli --json template list
docsy-cli --json template inspect ./template.docsytpl
docsy-cli --json template render ./template.docsytpl --output ./filled.docx --values-json @./values.json
docsy-cli --json template export-xlsx ./template.docsytpl --output ./batch-fields.xlsx
docsy-cli --json template validate-batch ./template.docsytpl --xlsx ./filled-data.xlsx
docsy-cli --json template batch-render ./template.docsytpl --xlsx ./filled-data.xlsx --output-dir ./batch-out
```

### 3.6 Video Frames (`video`) & A4 Photo Grid (`image`)

```bash
docsy-cli --json video probe ./recording.mp4
docsy-cli --json video extract ./recording.mp4 --output-dir ./frames --fps 1 --start 00:10 --end 01:00 --format jpg
docsy-cli --json video select-frames ./frames --dup-threshold 0.965 --scene-threshold 0.55

docsy-cli --json image analyze ./photos-folder
docsy-cli --json image layout ./photos-folder --output-dir ./out --format pdf --layout auto --dpi 300 --show-filename
```

## 4. Passing Complex Payloads via `--args-json`

Any complex command supports `--args-json <inline-json | @path/to/file.json | ->` (read from stdin when `-`), and explicit CLI flags (like `--output-dir`, `--quality`) override fields on top of `--args-json`. Prefer writing large payloads to a temporary JSON file `@payload.json` so shell quoting never corrupts Chinese text or multiline Markdown.
