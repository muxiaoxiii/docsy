# Docsy CLI (`docsy-cli`) 使用手册与 AI 扩展包

`docsy-cli` 是 **Docsy** 桌面端的无界面全功能命令行工具与独立扩展插件包，直接复用桌面端同源 Rust 核心库（`docsy_lib`），无需启动 GUI 窗口即可完成 PDF 处理、长图矢量切片、证据整理与目录生成、Markdown/Word 法律文书转换、`.docsytpl` 批量填表、视频抽帧判重及图片网格排版。

本目录同时提供标准 AI Agent 技能说明书 [`SKILL.md`](./SKILL.md)，便于 Claude Code、Antigravity、Codex、Cursor 等 AI 编程与办公助手一键挂载调用。

---

## 一、快速安装

### macOS / Linux

```bash
chmod +x install.sh
./install.sh
# 可选：同时安装 AI Agent Skill 到指定目录
./install.sh --skill-dir ~/.claude/skills/docsy-cli
```

默认将 `docsy-cli` 安装到 `~/.local/bin/docsy-cli`。如尚未在 `$PATH` 中，请将其加入 `~/.zshrc` 或 `~/.bashrc`：

```bash
export PATH="$HOME/.local/bin:$PATH"
```

### Windows (PowerShell)

```powershell
.\install.ps1
# 可选：同时复制 SKILL.md
.\install.ps1 -SkillDir "$HOME\.claude\skills\docsy-cli"
```

### 验证安装

```bash
docsy-cli --version --json
docsy-cli tools check --json
docsy-cli capabilities --json
```

---

## 二、全局参数与退出码

- `--json`：输出严格结构化 JSON（推荐供脚本与 AI 调用）：
  - 成功：`{"ok": true, "version": "1.3.0", "command": "...", "data": { ... }}`
  - 失败：`{"ok": false, "version": "1.3.0", "command": "...", "error": "错误原因"}`
- `-h` / `--help`：查看总帮助或各组帮助（如 `docsy-cli pdf --help`）
- `-V` / `--version`：输出当前版本
- 退出码：`0` 成功；`1` 运行期执行失败；`2` 命令或参数错误

---

## 三、命令全览

### 1. 系统与依赖诊断

| 命令 | 说明 |
| --- | --- |
| `docsy-cli capabilities --json` | 输出完整结构化能力清单，供 AI 工具自动发现 |
| `docsy-cli tools check [--name qpdf\|ffmpeg\|poppler\|libreoffice\|word\|wps\|doc2x]` | 检查外置工具可用性及路径 |
| `docsy-cli update check` | 检测 Mirror（`dl.muxiaoxi.top`）与 GitHub 最新版本 |

### 2. PDF 工具箱 (`pdf`)

| 命令 | 核心参数 | 说明 |
| --- | --- | --- |
| `pdf inspect <input>` | — | 综合探测页数、加密、书签、数字签名、防复制状态及网页采集元数据 |
| `pdf merge <in1> <in2>...` | `--output <out.pdf> [--duplex]` | 合并多份 PDF / Word 文件；`--duplex` 自动在奇数页文档后补白页 |
| `pdf extract <input>` | `--pages <1,3-5> [--output-dir <dir> \| --output <file>]` | 按页码区间提取页面 |
| `pdf split <input>` | `--ranges "证据1=1-3;证据2=4-7" --output-dir <dir> [--remove-blank]` | 批量拆分合并 PDF；也支持 `--args-json` |
| `pdf crop <input>` | `--left <f> --top <f> --right <f> --bottom <f> [--pages <spec>] [--target-ppi 50..600] [--output-dir <dir>]` | 按归一化比例裁剪页面四边，可选图像 PPI 降采 |
| `pdf compress <input>` | `[--level 1\|2\|3] [--output-dir <dir>]` | 压缩 PDF 体积（需 qpdf） |
| `pdf optimize <input>` | `[--output-dir <dir>]` | 无损去重压缩 PDF 对象（需 qpdf） |
| `pdf unlock <input>` | — | 移除 PDF 编辑/打印/复制密码限制（需 qpdf） |
| `pdf anti-copy <input>` | `[--detect \| --output <out.pdf> [--method cmap_scramble\|cmap_remove] [--remove]]` | 检测、施加或基于内置备份恢复防复制字体映射 |
| `pdf bookmarks <input>` | `[--remove]` | 检查或清理 PDF 书签目录 |
| `pdf word-to-pdf <input>` | `[--output <out.pdf>]` | 将 `.doc`/`.docx` 转为 PDF（自动调用 LibreOffice/Word/WPS） |
| `pdf image-to-pdf <img...>` | `[--output-dir <dir>] [--landscape] [--rows N] [--cols N] [--margin MM] [--gap MM]` | 图片直转或网格拼页输出 PDF |
| `pdf long-slice <input>` | `[--quality balanced\|print\|compact\|lossless] [--pdf-mode vector\|raster] [--auto-meta] [--header-title <t>] [--footer-text <t>]` | **纯本地网页采集 PDF 矢量切片 & 长图智能防腰斩切片** |
| `pdf long-slice-meta <input>` | — | 读取网页采集 PDF `/DocsyMeta` 或 `.docsy-capture.json` 元数据 |
| `pdf render-preview <input>` | `[--page 1] [--dpi 150] [--output <out.png>]` | 渲染 PDF 单页高清预览图并可选落盘为 PNG |

### 3. 证据工作台 (`evidence`)

| 命令 | 核心参数 | 说明 |
| --- | --- | --- |
| `evidence scan <folder>` | — | 扫描文件夹中的 PDF/Word/图片结构 |
| `evidence build` | `--args-json <json\|@file\|->` | 按分组配置打包证据 PDF（`BuildGroupPdfsArgs` 结构） |
| `evidence apply-rules` | `--args-json <json\|@file\|->` | 执行页眉/页脚/页码/批注清理/最终合并规则 |
| `evidence detect-hf <input>` | `[--args-json <...>]` | 检测已有 PDF 的重复页眉/页脚候选区间 |
| `evidence suggest-split <input>` | `[--args-json <...>]` | 根据页眉页码跳转自动推测合并证据拆分方案 |
| `evidence catalog` | `(--output <out.docx> \| --merged <merged.pdf>) --rows-json <json\|@file>` | 导出标准仿宋/黑体实线表格版「证据目录.docx」 |

### 4. Markdown 与文书互转 (`md`)

| 命令 | 核心参数 | 说明 |
| --- | --- | --- |
| `md convert <input>` | `[--format docx\|html\|md] [--style legal\|classic\|professional\|editorial\|vibrant\|compact] [--output-dir <dir>]` | 文件双向互转（`.md` → Word/HTML，或 `.docx/.doc/.html` → Markdown） |
| `md from-text` | `(--text <md> \| --stdin) [--format docx\|html] [--style legal] [--file-stem <name>] [--output-dir <dir>]` | 直接将 Markdown 文本管道/字符串转为排好版的 Word 文档 |
| `md pdf-to-md <input.pdf>` | `[--output-dir <dir>] [--start-page N] [--end-page N]` | 基于 PDF 文本层提取 Markdown 并自动剔除重复页眉页脚 |

### 5. `.docsytpl` 文书模板 (`template`)

| 命令 | 核心参数 | 说明 |
| --- | --- | --- |
| `template list` | — | 列出本地模板库里的全部 `.docsytpl` |
| `template inspect <file>` | — | 检查 `.docx` 占位符或读取 `.docsytpl` manifest |
| `template render <tpl.docsytpl>` | `--output <out.docx> (--values-json <json\|@file> \| --args-json <...>)` | 填充单份文书并清理未启用可选段落 |
| `template export-xlsx <tpl.docsytpl>` | `--output <fields.xlsx> [--defaults-json <...>]` | 导出配套 Excel 批量收集表 |
| `template validate-batch <tpl.docsytpl>` | `--xlsx <data.xlsx>` | 预校验 Excel 列匹配与必填项缺失情况 |
| `template batch-render <tpl.docsytpl>` | `--xlsx <data.xlsx> --output-dir <dir> [--name-pattern <pat>]` | 从 Excel 批量生成所有 Word 文书 |
| `template save` | `--args-json <json\|@file>` | 根据标注字段构建并保存 `.docsytpl` |

### 6. 视频抽帧 (`video`) 与 A4 图片排版 (`image`)

| 命令 | 核心参数 | 说明 |
| --- | --- | --- |
| `video check-ffmpeg` | — | 检测 FFmpeg 及 `drawtext` 水印滤镜支持状态 |
| `video probe <video>` | — | 探测分辨率、帧率、时长与编码格式 |
| `video extract <video>` | `--output-dir <dir> [--fps 1] [--start <t>] [--end <t>] [--format jpg\|png]` | 按时间段抽取关键帧图像 |
| `video select-frames <dir\|img...>` | `[--dup-threshold 0.965] [--scene-threshold 0.55]` | 纯 Rust 对已抽帧序列做去重与连续性智能判定 |
| `image analyze <folder\|img...>` | — | 统计图片尺寸并计算推荐 A4 网格布局 |
| `image layout <folder\|img...>` | `--output-dir <dir> [--format pdf\|png\|jpg] [--layout auto\|2x2] [--dpi 300] [--show-filename]` | 将证据照片拼图输出为带文件名标注的 A4 PDF 或图片 |

---

## 四、常见组合工作流示例

```bash
# 1. Chrome 插件采集网页 PDF -> 自动回填网页标题/URL/日期并做 A4 矢量无损切片
docsy-cli --json pdf long-slice ~/Downloads/web-capture.pdf \
  --auto-meta --quality balanced --pdf-mode vector \
  --header-title "{title}" --footer-text "{url}" \
  --output-dir ./archives

# 2. 通过管道将 AI 撰写的 Markdown 直接生成法律文书（仿宋小四正文 + 公文标题体系）
cat <<'EOF' | docsy-cli --json md from-text --stdin --style legal --file-stem 代理词 --output-dir ./out
# 民事二审代理词

## 一、核心代理意见

一审认定事实不清，适用法律存在偏差……
EOF
```

## 五、挂载给 AI Agent 使用

1. **Claude Code / Antigravity**：将本目录中的 [`SKILL.md`](./SKILL.md) 复制到 `~/.claude/skills/docsy-cli/SKILL.md`（或工作区 `.claude/skills/docsy-cli/SKILL.md`）。
2. **其他支持自定义工具的 Agent**：在系统提示词中引用 `SKILL.md`，或指示 Agent 启动时执行 `docsy-cli capabilities --json` 动态获取最新命令契约。
