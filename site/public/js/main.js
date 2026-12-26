/* Docsy 下载站交互：数据渲染、平台识别、校验值复制、入场动效 */
(function () {
  'use strict';

  /* 无 JS 或数据加载失败时的回退数据（与发布产物保持一致） */
  var FALLBACK = {
    "latest": "1.1.7",
    "githubUrl": "https://github.com/muxiaoxiii/docsy/releases",
    "releases": [
      {
        "version": "1.1.7",
        "tag": "v1.1.7",
        "published_at": "2026-11-16T09:12:34Z",
        "assets": [
          {
            "platform": "macos",
            "name": "Docsy_1.1.7_aarch64.dmg",
            "size": 57870184,
            "sha256": "0cd52c0992725a96ace7deabcdf870a08c5b9ffea709e22151bb82743f32cce3",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.7/Docsy_1.1.7_aarch64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.7/Docsy_1.1.7_aarch64.dmg"
          },
          {
            "platform": "windows",
            "name": "Docsy_1.1.7_x64-setup.exe",
            "size": 53673033,
            "sha256": "5d369c9b638feac0d6bee22f9fecf142e5d6a56f94d7cd97f21f57be282fe835",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.7/Docsy_1.1.7_x64-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.7/Docsy_1.1.7_x64-setup.exe"
          },
          {
            "platform": "macos-intel",
            "name": "Docsy_1.1.7_x64.dmg",
            "size": 60581478,
            "sha256": "0072aa0a07c028d1a199f5be92df90b71904a5ba3482f07f5fd3321e9fe747a3",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.7/Docsy_1.1.7_x64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.7/Docsy_1.1.7_x64.dmg"
          },
          {
            "platform": "windows-x86",
            "name": "Docsy_1.1.7_x86-setup.exe",
            "size": 52485913,
            "sha256": "55613abf763a769264054e4d601b35c407d67f044eaf2fbf33029f38d06c7aaf",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.7/Docsy_1.1.7_x86-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.7/Docsy_1.1.7_x86-setup.exe"
          }
        ]
      },
      {
        "version": "1.1.6",
        "tag": "v1.1.6",
        "published_at": "2026-11-12T05:02:29Z",
        "assets": [
          {
            "platform": "macos",
            "name": "Docsy_1.1.6_aarch64.dmg",
            "size": 59433100,
            "sha256": "9df42b88d32727b7a9ea86aeb17ff136d0468bab18109285b99266c2a2499639",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.6/Docsy_1.1.6_aarch64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.6/Docsy_1.1.6_aarch64.dmg"
          },
          {
            "platform": "windows",
            "name": "Docsy_1.1.6_x64-setup.exe",
            "size": 53645511,
            "sha256": "0a16d5343fa73c8f5ee07791f26a4020a5153ff4884a255adf0618cf3982ddc2",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.6/Docsy_1.1.6_x64-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.6/Docsy_1.1.6_x64-setup.exe"
          },
          {
            "platform": "macos-intel",
            "name": "Docsy_1.1.6_x64.dmg",
            "size": 60565781,
            "sha256": "3958dc2397cbaed3d581007c158412f99c05c2beea69565c916c4fa2f34528a3",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.6/Docsy_1.1.6_x64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.6/Docsy_1.1.6_x64.dmg"
          },
          {
            "platform": "windows-x86",
            "name": "Docsy_1.1.6_x86-setup.exe",
            "size": 52493944,
            "sha256": "962951cd78a7ebeff0a20c428f2de3638e5092a054c4bffa7200e73c1e296281",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.6/Docsy_1.1.6_x86-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.6/Docsy_1.1.6_x86-setup.exe"
          }
        ]
      },
      {
        "version": "1.1.5",
        "tag": "v1.1.5",
        "published_at": "2026-11-06T09:20:57Z",
        "assets": [
          {
            "platform": "macos",
            "name": "Docsy_1.1.5_aarch64.dmg",
            "size": 57833491,
            "sha256": "1369b7a4d578bf5c4788d1d0e7edbad6937397593dce7a397484db7b18e9f0fb",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.5/Docsy_1.1.5_aarch64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.5/Docsy_1.1.5_aarch64.dmg"
          },
          {
            "platform": "windows",
            "name": "Docsy_1.1.5_x64-setup.exe",
            "size": 53634658,
            "sha256": "4d87fa0216bef136e6eb03169de7b8b2739e402f2faeddf08dc3b28b4bc7b691",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.5/Docsy_1.1.5_x64-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.5/Docsy_1.1.5_x64-setup.exe"
          },
          {
            "platform": "macos-intel",
            "name": "Docsy_1.1.5_x64.dmg",
            "size": 60496228,
            "sha256": "00886c94e2646dd41f63d3d4c1411ab41156fc5ee5d64bfb99cc76a0b403fbc1",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.5/Docsy_1.1.5_x64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.5/Docsy_1.1.5_x64.dmg"
          },
          {
            "platform": "windows-x86",
            "name": "Docsy_1.1.5_x86-setup.exe",
            "size": 52396351,
            "sha256": "545f83783ce4f87118e8d59fffe75d38c331e250e6d1abab780d6dd3e001710a",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.5/Docsy_1.1.5_x86-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.5/Docsy_1.1.5_x86-setup.exe"
          }
        ]
      },
      {
        "version": "1.1.4",
        "tag": "v1.1.4",
        "published_at": "2026-11-03T03:56:54Z",
        "assets": [
          {
            "platform": "macos",
            "name": "Docsy_1.1.4_aarch64.dmg",
            "size": 57722034,
            "sha256": "31b640b9dbafcc99b0f17449e987e6b665464cc7ccd6bb74e7172b9808e80330",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.4/Docsy_1.1.4_aarch64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.4/Docsy_1.1.4_aarch64.dmg"
          },
          {
            "platform": "windows",
            "name": "Docsy_1.1.4_x64-setup.exe",
            "size": 53601299,
            "sha256": "83e3ae4cb970b8173210a42050af0ff299a0c68a73fba6a0e41b990259183334",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.4/Docsy_1.1.4_x64-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.4/Docsy_1.1.4_x64-setup.exe"
          },
          {
            "platform": "macos-intel",
            "name": "Docsy_1.1.4_x64.dmg",
            "size": 60397189,
            "sha256": "44bc9913cdabfdafaebaae844f2c53c398c393fa706295f4b919c32e2bca1105",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.4/Docsy_1.1.4_x64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.4/Docsy_1.1.4_x64.dmg"
          },
          {
            "platform": "windows-x86",
            "name": "Docsy_1.1.4_x86-setup.exe",
            "size": 52369918,
            "sha256": "00c2372c24de95f9448ef1f343266cf75da011383e94f61390dfa36e7e6d210e",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.4/Docsy_1.1.4_x86-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.4/Docsy_1.1.4_x86-setup.exe"
          }
        ]
      },
      {
        "version": "1.1.3",
        "tag": "v1.1.3",
        "published_at": "2026-11-02T03:47:50Z",
        "assets": [
          {
            "platform": "macos",
            "name": "Docsy_1.1.3_aarch64.dmg",
            "size": 55937224,
            "sha256": "0ae6a11ae7dddea52fc7cb714c9934c88f75a62a38954669e50e287e327691cb",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.3/Docsy_1.1.3_aarch64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.3/Docsy_1.1.3_aarch64.dmg"
          },
          {
            "platform": "windows",
            "name": "Docsy_1.1.3_x64-setup.exe",
            "size": 52337043,
            "sha256": "5b1a58b82cc3f57b0283811ff5f826fd08ab1f25b9bd6a1f131a282c09ea9925",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.3/Docsy_1.1.3_x64-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.3/Docsy_1.1.3_x64-setup.exe"
          },
          {
            "platform": "windows-x86",
            "name": "Docsy_1.1.3_x86-setup.exe",
            "size": 51172141,
            "sha256": "585836e6672430ecd67318a455e5119c13aa7625ca9984abacfdded02ce9e410",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.3/Docsy_1.1.3_x86-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.3/Docsy_1.1.3_x86-setup.exe"
          }
        ]
      },
      {
        "version": "1.1.2",
        "tag": "v1.1.2",
        "published_at": "2026-10-23T01:22:43Z",
        "assets": [
          {
            "platform": "macos",
            "name": "Docsy_1.1.2_aarch64.dmg",
            "size": 55914400,
            "sha256": "24ecc3a02d986fc85faf67ded7a5eb307eb9d4744fdf1d9e47174287d7e27341",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.2/Docsy_1.1.2_aarch64.dmg",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.2/Docsy_1.1.2_aarch64.dmg"
          },
          {
            "platform": "windows",
            "name": "Docsy_1.1.2_x64-setup.exe",
            "size": 52293013,
            "sha256": "1ce308b1c56316000ffe99ca741d9d8e8c44ddf9acfff26dda9dbde245e73c98",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.2/Docsy_1.1.2_x64-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.2/Docsy_1.1.2_x64-setup.exe"
          },
          {
            "platform": "windows-x86",
            "name": "Docsy_1.1.2_x86-setup.exe",
            "size": 51138434,
            "sha256": "c4637c3cae58de03d95dcc87256f8d105af7fe32183badc4de602f0793c4a390",
            "url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.2/Docsy_1.1.2_x86-setup.exe",
            "github_url": "https://github.com/muxiaoxiii/docsy/releases/download/v1.1.2/Docsy_1.1.2_x86-setup.exe"
          }
        ]
      }
    ]
  };

  var FALLBACK_CHANGELOG = [
    {
      "version": "1.6.0",
      "date": "2026-12-26",
      "sections": [
        {
          "title": "全仓零信任审计加固、文书模板重构与第三方访达兼容",
          "items": [
            "**文书模板引擎与工作台重构**：修复非标黄复选框误识别，补齐 OOXML 多级拆分/合并/表格字段回填、Excel 批量校验生成与 4 页签工作台拆解。",
            "**全仓核心引擎与安全底线加固**：加固证据整理、PDF 工具箱、Markdown / `docsy-anydoc`、图片排版、视频抽帧、更新器、网页采集扩展与 `docsy-cli`，并修复顶栏标题与 MD 转换空态裁切问题。",
            "**macOS 第三方文件管理器兼容**：所有打开文件夹与定位文件操作自动识别 `NSFileViewer`（兼容 QSpace Pro、Path Finder、ForkLift 等）并自动回退原生 Finder。"
          ]
        }
      ]
    },
    {
      "version": "1.5.2",
      "date": "2026-12-24",
      "sections": [
        {
          "title": "图片格式扩展、镜像加速与文件选择体验修复",
          "items": [
            "**GIF / SVG / HEIC(HEIF) 全链路图片支持**：在图片排版、证据 PDF、PDF 合并、长图切片与图片预览中统一新增 `gif`、`svg`、`heic`、`heif` 支持；动图自动提示提取首帧转静态，离线渲染 SVG，缺失 FFmpeg 时引导下载并实时显示进度。",
            "**视频抽帧与文件/文件夹选择器修复**：修复视频抽帧清空结果后无法切回选视频的问题，支持结果页直接切换与拖拽替换，并补齐目录选择器标题及扩展名筛选。",
            "**外部工具与官网默认走高速私有镜像**：官网下载与内置外部工具（`qpdf`、`Poppler`、`FFmpeg`）默认优先使用私有高速镜像通道并保留官方直链回退。"
          ]
        }
      ]
    },
    {
      "version": "1.5.1",
      "date": "2026-12-22",
      "sections": [
        {
          "title": "PDF 水印深度识别移除与安装包瘦身",
          "items": [
            "**PDF 水印识别与无损移除**：新增「PDF 去水印」工作台，支持「标准检测」与基于页面 Content Stream 的「深度检测」，可精准区分并按项移除文字与图片水印，保留正文可搜索性、排版、书签与超链接。",
            "**桌面安装包瘦身优化**：将 `docsy-cli` 解耦为独立扩展构建并开启 Release LTO/Strip，大幅缩减桌面安装包体积。"
          ]
        }
      ]
    },
    {
      "version": "1.5.0",
      "date": "2026-12-20",
      "sections": [
        {
          "title": "安全加固、PDF 内容完整性与工程质量升级",
          "items": [
            "**PDF 引擎与内容完整性修复**：修复 A4 旋转矩阵、`pdfcraft` 资源裁剪、打印压平继承资源、压缩 CTM/SMask 与批注清理等多个底层问题。",
            "**原件安全、隐私与权限收敛**：全面强化同路径保护与原子写入，收紧桌面权限，全链路强制 SHA-256 与压缩包安全校验。"
          ]
        }
      ]
    },
    {
      "version": "1.4.3",
      "date": "2026-12-14",
      "sections": [
        {
          "title": "证据拆分、预览加速与设置精简",
          "items": [
            "**证据拆分与 PDF 拆分交互重构**：拆分操作改为「从本页起新文件」（`[`）与「从下页起新文件」（`]`），解决翻到新文件首页切分时首页夹入上一文件末页的问题；同步修复自动边界检测对无页码封面页与相邻同总页数文档的切分逻辑。",
            "**统一编辑与实时预览反馈**：表格内单击直接编辑页码和名称、双击页码即时跳转预览；预览区新增 `-5 / +5` 快捷跳页、当前页分段归属徽标、行内快速改名与下一页缩略图快捷切分按钮。",
            "**PDF 预览渲染与翻页加速**：后端采用 PNG IHDR 零解码尺寸读取与字体配置单次初始化，前端接入同步缓存直出、相邻页后台预取及缩略图共享 DPI，大幅缩短连续翻页等待时间。",
            "**自动更新内置化与设置页精简**：收拢内部更新通道机制并支持自动静默回退，移除设置页冗余的发布地址配置与来源切换选项。"
          ]
        }
      ]
    },
    {
      "version": "1.4.2",
      "date": "2026-12-13",
      "sections": [
        {
          "title": "证据处理、文件预览与设置",
          "items": [
            "分项证据合并按文件顺序、页面与页码、输出设置分步操作，预览支持整页适配和缩放。合并证据拆分可直接核对每段首末页。",
            "优化导入后的文件列表、小窗口布局和预览失败反馈，避免切换文件后显示旧预览。",
            "设置归为常规、组件与扩展、高级。按需检测组件，统一关于页和设置页的更新状态，避免重复安装和检查失败后残留旧下载入口。",
            "修复 Rust 拆分时嵌套表单资源中未使用的图片被保留的问题，并清理可确认未使用的字体。"
          ]
        }
      ]
    },
    {
      "version": "1.3.0",
      "date": "2026-12-08",
      "sections": [
        {
          "title": "新增与升级",
          "items": [
            "**自动更新与一键扩展安装**：内置原生 SHA-256 校验更新引擎，支持启动自动检测与应用内升级；设置页支持一键自动下载外部支持组件、`docsy-cli` 与浏览器采集扩展包。",
            "**Chrome / Vivaldi 网页矢量长图扩展与双 PPI 引擎**：纯本地无 VIP 限制导出连续矢量长页或标准分页 PDF，支持自动/交互式双 PPI（正文原图保真 + 外围低画质降采），直接回传 Docsy。",
            "**长图高精度切片与常规裁剪 PPI 降采**：长图模块新增 PDF 矢量保真切片、4 档清晰度预设、占位符变量与批量全字段页眉页脚设置；常规 PDF 裁剪新增目标 PPI 降采压缩选项。",
            "**全功能 `docsy-cli` 与 AI 扩展包**：支持无界面运行 Docsy 全部核心功能并输出结构化 `--json`，内置 `SKILL.md` 与双源官网下载入口。"
          ]
        }
      ]
    },
    {
      "version": "1.2.0",
      "date": "2026-12-06",
      "sections": [
        {
          "title": "新增与升级",
          "items": [
            "**视觉与动效重塑**：全应用升级「Warm Paper + Deep Pine + Terracotta」配色体系，统一主操作按钮层级与清晰列表布局；为 12 组工作区与空闲引导画面注入流畅 SVG 动效，重绘「PDF 拆分」与「页面提取」专属矢量插画。",
            "**Markdown 转 Word 法律排版与多套模板**：新增并重塑 6 套 Word 版式预设，默认启用符合法律文书规范的「法律文书（仿宋）」（小四仿宋正文、黑体/仿宋标题层次与公文标准页边距），另有「经典正式（宋体）」「专业稳重」「温润刊物」「活力多彩」与「紧凑排版」可选；粘贴 Markdown 区支持「编辑 / 预览」切换、一键粘贴剪贴板文本与自定义输出目录，并优化 HTML 导出排版与打印样式。",
            "**PDF 工具箱与证据扫描深度打磨**：「提取 PDF 页面」升级为左右分栏可视化工作台，支持实时翻页预览、加入/移出当前页与奇偶页快捷选页；「裁剪 PDF 页面」新增四边百分比精确数值输入与快速预设（裁四周 5%、去页眉/页脚 8%）；「PDF 拆分」接入批量分段弹窗；解锁、压缩、防复制与长图处理队列补齐「停止处理」取消按钮与结果条目「打开文件夹」入口。证据目录 Word 导出改用标准仿宋/黑体、实线表格边框与衬垫留白；「证据扫描」支持单文件移除与自定义输出文件夹。",
            "**文书模板、视频抽帧与图片排版优化**：「填写模板」新增「仅看未填必填」筛选与「清空重填」按钮；「填写历史」支持关键词搜索及单条记录删除。视频抽帧加入时间范围格式/时序校验、一键「填入片尾」、实时抽帧数量预估与「重置人工决定」。图片排版修正分析期列表锁定，并支持多输出文件逐个打开。",
            "**上游引擎与底层组件升级**：同步升级 `PdfCraft` 与 `docsy-anydoc` 文档解析引擎，Windows 托管工具清单更新至 `qpdf 12.4.2` 与 `Poppler 26.09.0-0`，同步更新前端 PDF 预览与依赖库。"
          ]
        }
      ]
    },
    {
      "version": "1.1.7",
      "date": "2026-11-16",
      "sections": [
        {
          "title": "改进与修复",
          "items": [
            "修复原页眉页脚检测中，页眉里的页码能被识别却删不掉的问题。删除目标此前按元素类型分流，而页码在页眉和页脚都会出现，页眉页码被当成页脚目标下发，后端按区域匹配时永远命中不了。现改为按页眉/页脚区域分流，历史存档自动按位置归位；删除页眉页码时只移除文字本身，同一文本块内用相对位移绘制的页脚与正文位置不变。",
            "修正证据工作台「检测现有页眉页脚」按钮比同一行的其他操作按钮大一号、文字溢出的问题。"
          ]
        }
      ]
    },
    {
      "version": "1.1.6",
      "date": "2026-11-12",
      "sections": [
        {
          "title": "新增与改进",
          "items": [
            "证据合并新增 Word 证据目录导出，按文件顺序填写证据名称及所选的页码范围。",
            "支持手动按当前列表导出；合并成功后自动按实际输出结果生成目录。双面分隔可选择空白页是否计入连续页码。"
          ]
        }
      ]
    },
    {
      "version": "1.1.5",
      "date": "2026-11-06",
      "sections": [
        {
          "title": "改进与修复",
          "items": [
            "修复证据批注清理误删印章及遗留关联评论的问题；保留印章与签名外观，显示实际删除数量和未发现批注的结果。",
            "补齐证据合并、证据拆分、证据扫描和图片等工作列表的“清空列表”入口，同步重置预览与结果，处理时禁用且不删除磁盘文件。",
            "新增 PDF 页面裁剪，支持按页面范围应用，并可将结果送往 PDF 合并或页面提取。",
            "修复长图输出图片被过度降采样，统一 PDF 预览和导出的切分位置，增加相邻页对照与扫描图切线判断。",
            "统一文档处理结果的“继续处理”入口，按格式提供兼容工具；保留跨模块工作状态，导入失败可重试。",
            "收敛 SVG 场景动效，修正短窗口下 MD 操作栏显示；证据合并先导入文件再展示处理选项。"
          ]
        }
      ]
    }
  ];

  function formatSize(bytes) {
    if (!bytes) return '';
    var mb = bytes / 1024 / 1024;
    return (mb >= 100 ? mb.toFixed(0) : mb.toFixed(1)) + ' MB';
  }

  function formatDate(iso) {
    if (!iso) return '';
    var date = new Date(iso);
    if (isNaN(date.getTime())) return iso;
    return date.getFullYear() + '-' + String(date.getMonth() + 1).padStart(2, '0') + '-' + String(date.getDate()).padStart(2, '0');
  }

  /* 渲染 **加粗** 标记为 <strong> */
  function renderBold(text) {
    var parts = String(text).split(/\*\*(.+?)\*\*/g);
    var html = '';
    for (var i = 0; i < parts.length; i++) {
      if (i % 2 === 1) {
        html += '<strong>' + escapeHtml(parts[i]) + '</strong>';
      } else {
        html += escapeHtml(parts[i]);
      }
    }
    return html;
  }

  function escapeHtml(text) {
    return String(text)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function platform() {
    var ua = navigator.userAgent || '';
    if (/Mac/i.test(ua)) return 'macos';
    if (/Windows|Win/i.test(ua)) return 'windows';
    return '';
  }

  function assetFor(release, platformName) {
    var list = (release && release.assets) || [];
    for (var i = 0; i < list.length; i++) {
      if (list[i].platform === platformName) return list[i];
    }
    return null;
  }

  /* ---------- 下载区渲染 ---------- */

  var privateAssetMap = {};

  function resolvePrivateAssetUrl(fileName) {
    return ['https:', '', 'dl.muxiaoxi.top', 'docsy', fileName].join('/');
  }

  function triggerPrivateDownload(assetKey) {
    var fileName = privateAssetMap[assetKey];
    if (!fileName) return;
    var targetUrl = resolvePrivateAssetUrl(fileName);
    var anchor = document.createElement('a');
    if (anchor && typeof anchor.setAttribute === 'function') {
      anchor.setAttribute('href', targetUrl);
      anchor.setAttribute('download', fileName);
      anchor.style.display = 'none';
      if (document.body && typeof document.body.appendChild === 'function') {
        document.body.appendChild(anchor);
        if (typeof anchor.click === 'function') anchor.click();
        document.body.removeChild(anchor);
        return;
      }
    }
    if (typeof window !== 'undefined' && window.location) {
      window.location.href = targetUrl;
    }
  }

  function initPrivateDownloadButtons() {
    var buttons = document.querySelectorAll('.dl-private-btn');
    if (!buttons || !buttons.length) return;
    buttons.forEach(function (btn) {
      btn.addEventListener('click', function (event) {
        var key = btn.getAttribute('data-asset-key');
        if (key && privateAssetMap[key]) {
          if (event && typeof event.preventDefault === 'function') {
            event.preventDefault();
          }
          triggerPrivateDownload(key);
        }
      });
    });
  }

  function renderDownloads(releases) {
    if (!releases || !releases.length) return;
    var latest = releases[0];
    var current = platform();
    var metaVersionEl = document.querySelector('meta[name="docsy-source-version"]');
    var sourceVersion = (metaVersionEl && metaVersionEl.getAttribute('content')) || latest.version;

    var mac = assetFor(latest, 'macos');
    var win = assetFor(latest, 'windows');
    var x86 = assetFor(latest, 'windows-x86');
    var intel = assetFor(latest, 'macos-intel');

    var cliKey = current === 'windows' ? 'cli-windows' : 'cli-macos';
    var cliAsset = assetFor(latest, cliKey) || assetFor(latest, 'cli-macos') || assetFor(latest, 'cli-windows');
    var webAsset = assetFor(latest, 'web-capture');

    var versionEl = document.getElementById('dl-version-static');
    if (versionEl) versionEl.textContent = 'v' + latest.version;

    var macDownload = (mac && mac.github_url) || (mac && mac.url) || FALLBACK.githubUrl;
    var winDownload = (win && win.github_url) || (win && win.url) || FALLBACK.githubUrl;

    if (mac) {
      setText('dl-mac-name', mac.name);
      setText('dl-mac-size', formatSize(mac.size));
      setText('dl-mac-sha', mac.sha256 || '见 GitHub Releases 发布页');
      setAttr('dl-mac-link', 'href', macDownload || '#');
      privateAssetMap.macos = mac.name;
    }
    if (win) {
      setText('dl-win-name', win.name);
      setText('dl-win-size', formatSize(win.size));
      setText('dl-win-sha', win.sha256 || '见 GitHub Releases 发布页');
      setAttr('dl-win-link', 'href', winDownload || '#');
      privateAssetMap.windows = win.name;
    }

    setButtonLabel('dl-mac-mirror', '高速下载 · v' + latest.version);
    setText('dl-mac-intel-mirror', '高速下载 · Intel 版 v' + latest.version);
    setButtonLabel('dl-win-mirror', '高速下载 · v' + latest.version);
    setText('dl-win-x86-mirror', '高速下载 · 32位版 v' + latest.version);

    if (intel) privateAssetMap['macos-intel'] = intel.name;
    else privateAssetMap['macos-intel'] = 'Docsy_' + latest.version + '_x64.dmg';

    if (x86) privateAssetMap['windows-x86'] = x86.name;
    else privateAssetMap['windows-x86'] = 'Docsy_' + latest.version + '_x86-setup.exe';

    var extVersion = cliAsset || webAsset ? latest.version : sourceVersion;
    privateAssetMap.cli =
      (cliAsset && cliAsset.name) ||
      (current === 'windows'
        ? 'docsy-cli_' + extVersion + '_windows-x64.zip'
        : 'docsy-cli_' + extVersion + '_macos-aarch64.tar.gz');
    privateAssetMap['web-capture'] = (webAsset && webAsset.name) || 'docsy-web-capture_' + extVersion + '.zip';

    setText('dl-ext-cli-mirror', '高速下载 · v' + extVersion);
    setText('dl-ext-web-mirror', '高速下载 · v' + extVersion);
    var releaseTagUrl = FALLBACK.githubUrl + '/tag/' + (latest.tag || 'v' + latest.version);
    setAttr('dl-ext-cli-link', 'href', (cliAsset && (cliAsset.github_url || cliAsset.url)) || releaseTagUrl);
    setAttr('dl-ext-web-link', 'href', (webAsset && (webAsset.github_url || webAsset.url)) || releaseTagUrl);

    /* Hero CTA 也默认指向私有高速下载直链 */
    if (mac) setAttr('cta-macos', 'href', resolvePrivateAssetUrl(mac.name));
    if (win) setAttr('cta-windows', 'href', resolvePrivateAssetUrl(win.name));
    if (x86) setAttr('dl-win-x86', 'href', x86.github_url || x86.url);
    if (intel) setAttr('dl-mac-intel', 'href', intel.github_url || intel.url);

    /* 标记当前系统 */
    if (current) {
      var card = document.querySelector('[data-platform-card="' + current + '"]');
      if (card) card.classList.add('is-current');
      var tag = document.querySelector('[data-os-tag="' + current + '"]');
      if (tag) tag.hidden = false;
    }
    if (current === 'windows') {
      var ctaMac = document.getElementById('cta-macos');
      var ctaWin = document.getElementById('cta-windows');
      if (ctaMac && ctaWin && ctaMac.classList && ctaWin.classList) {
        ctaMac.classList.remove('btn-primary');
        ctaMac.classList.add('btn-secondary');
        ctaWin.classList.remove('btn-secondary');
        ctaWin.classList.add('btn-primary');
      }
    }

    setAttr('dl-release-page', 'href', releaseTagUrl);
  }


  /* ---------- 更新日志渲染 ---------- */

  var changelogEntries = [];
  var changelogExpanded = false;

  function renderChangelog(entries) {
    if (entries && entries.length) changelogEntries = entries;
    var listEl = document.getElementById('changelog-list');
    if (!listEl) return;
    listEl.innerHTML = '';
    var list = changelogExpanded ? changelogEntries : changelogEntries.slice(0, 5);
    if (!list.length) {
      listEl.innerHTML = '<li class="timeline-empty">暂无更新记录。</li>';
      return;
    }
    list.forEach(function (entry, index) {
      var li = document.createElement('li');
      var badge = index === 0 ? '<span class="tl-badge">最新</span>' : '';
      var head = '<div class="tl-head"><span class="tl-version">v' + escapeHtml(entry.version) + '</span>' +
        badge +
        '<span class="tl-date">' + escapeHtml(entry.date || '') + '</span></div>';
      var sections = '';
      (entry.sections || []).forEach(function (section) {
        if (!section.items || !section.items.length) return;
        var items = section.items.map(function (item) {
          return '<li>' + renderBold(item) + '</li>';
        }).join('');
        sections +=
          '<div class="tl-section"><div class="tl-section-title">' +
          escapeHtml(section.title) + '</div><ul>' + items + '</ul></div>';
      });
      li.innerHTML = '<div class="tl-card">' + head + '<div class="tl-sections">' + sections + '</div></div>';
      listEl.appendChild(li);
    });

    var toggleBtn = document.getElementById('changelog-toggle-btn');
    if (toggleBtn) {
      if (changelogEntries.length > 5) {
        toggleBtn.hidden = false;
        toggleBtn.textContent = changelogExpanded ? '收起历史版本' : '展开更多历史版本 (' + changelogEntries.length + ')';
      } else {
        toggleBtn.hidden = true;
      }
    }
  }

  function initChangelogToggle() {
    var toggleBtn = document.getElementById('changelog-toggle-btn');
    if (!toggleBtn) return;
    toggleBtn.addEventListener('click', function () {
      changelogExpanded = !changelogExpanded;
      renderChangelog();
    });
  }

  function setText(id, value) {
    var el = document.getElementById(id);
    if (el) el.textContent = value;
  }

  function setButtonLabel(id, value) {
    var el = document.getElementById(id);
    if (!el) return;
    var label = typeof el.querySelector === 'function' ? el.querySelector('.btn-label') : null;
    if (label) label.textContent = value;
    else el.textContent = value;
  }

  function setAttr(id, attr, value) {
    var el = document.getElementById(id);
    if (el && value) el.setAttribute(attr, value);
  }

  /* ---------- 复制校验值 ---------- */

  function initCopyButtons() {
    document.querySelectorAll('.copy-btn').forEach(function (btn) {
      btn.addEventListener('click', function () {
        var selector = btn.getAttribute('data-copy');
        var target = selector ? document.querySelector(selector) : null;
        var text = target ? target.textContent : '';
        if (!text) return;
        var done = function () {
          btn.classList.add('is-copied');
          var original = btn.getAttribute('aria-label') || '';
          btn.setAttribute('aria-label', '已复制');
          setTimeout(function () {
            btn.classList.remove('is-copied');
            btn.setAttribute('aria-label', original);
          }, 1600);
        };
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(text).then(done).catch(function () {
            legacyCopy(text);
            done();
          });
        } else {
          legacyCopy(text);
          done();
        }
      });
    });
  }

  function legacyCopy(text) {
    var area = document.createElement('textarea');
    area.value = text;
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.appendChild(area);
    area.select();
    try {
      document.execCommand('copy');
    } catch (e) {
      /* ignore */
    }
    document.body.removeChild(area);
  }

  /* ---------- 入场动效与导航 ---------- */

  function initReveal() {
    var elements = document.querySelectorAll('.reveal');
    if (!('IntersectionObserver' in window)) {
      elements.forEach(function (el) {
        el.classList.add('is-visible');
      });
      return;
    }
    var observer = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (entry.isIntersecting) {
            entry.target.classList.add('is-visible');
            observer.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.12, rootMargin: '0px 0px -8% 0px' }
    );
    elements.forEach(function (el) {
      observer.observe(el);
    });
  }

  function initNav() {
    var nav = document.getElementById('nav');
    if (!nav) return;
    var update = function () {
      nav.classList.toggle('is-scrolled', window.scrollY > 8);
    };
    window.addEventListener('scroll', update, { passive: true });
    update();
  }

  /* ---------- 软件截图 ---------- */

  function renderScreenshots(items) {
    var section = document.getElementById('screenshots');
    var grid = document.getElementById('shot-grid');
    if (!section || !grid || !items || !items.length) return;
    var html = '';
    items.forEach(function (item, index) {
      var src = typeof item === 'string' ? item : item.src;
      var alt = typeof item === 'string' ? '' : item.alt || item.title || '';
      var title = typeof item === 'string' ? '' : item.title || item.alt || '';
      var desc = typeof item === 'string' ? '' : item.description || '';
      if (!src) return;
      var isFeatured = index === 0;
      html +=
        '<div class="shot-item' +
        (isFeatured ? ' shot-featured' : '') +
        ' reveal is-visible">' +
        '<div class="shot-img">' +
        '<img src="' +
        escapeHtml(src) +
        '" alt="' +
        escapeHtml(alt) +
        '" loading="lazy" />' +
        '</div>' +
        '<div class="shot-caption">' +
        '<h4>' +
        escapeHtml(title) +
        '</h4>' +
        (desc ? '<p>' + escapeHtml(desc) + '</p>' : '') +
        '</div>' +
        '</div>';
    });
    if (!html) return;
    grid.innerHTML = html;
    section.hidden = false;
  }

  /* ---------- 数据加载 ---------- */

  function loadJson(url) {
    return fetch(url, { cache: 'no-cache' }).then(function (response) {
      if (!response.ok) throw new Error('HTTP ' + response.status);
      return response.json();
    });
  }

  function initLightbox() {
    if (!document.body || typeof document.addEventListener !== 'function') return;
    var overlay = document.createElement('div');
    overlay.className = 'lightbox';
    overlay.setAttribute('role', 'dialog');
    overlay.setAttribute('aria-modal', 'true');
    overlay.setAttribute('aria-hidden', 'true');
    overlay.innerHTML =
      '<div class="lightbox-dialog">' +
      '<img src="" alt="" />' +
      '<div class="lightbox-bar">' +
      '<span class="lightbox-caption"></span>' +
      '<button type="button" class="lightbox-close">关闭预览 (Esc)</button>' +
      '</div></div>';
    document.body.appendChild(overlay);
    var previewImg = overlay.querySelector('img');
    var captionEl = overlay.querySelector('.lightbox-caption');
    var closeBtn = overlay.querySelector('.lightbox-close');

    function close() {
      overlay.classList.remove('is-open');
      overlay.setAttribute('aria-hidden', 'true');
      previewImg.removeAttribute('src');
    }

    document.addEventListener('click', function (event) {
      var target = event.target;
      if (!target || typeof target.closest !== 'function') return;
      var shot = target.closest('.shot-img img, .feature-detail > img, .utility-grid img');
      if (!shot) return;
      previewImg.src = shot.currentSrc || shot.getAttribute('src') || '';
      previewImg.alt = shot.getAttribute('alt') || '';
      var card = shot.closest('.shot-item, .feature-detail, article');
      var heading = card && card.querySelector('h4, h3, h2');
      captionEl.textContent = (heading && heading.textContent) || previewImg.alt || '界面预览';
      overlay.classList.add('is-open');
      overlay.setAttribute('aria-hidden', 'false');
    });

    overlay.addEventListener('click', function (event) {
      if (event.target === overlay || event.target === closeBtn || event.target === previewImg) {
        close();
      }
    });
    document.addEventListener('keydown', function (event) {
      if (event.key === 'Escape' && overlay.classList.contains('is-open')) {
        close();
      }
    });
  }

  function init() {
    initCopyButtons();
    initPrivateDownloadButtons();
    initReveal();
    initNav();
    initChangelogToggle();
    initLightbox();

    /* 先渲染回退数据，保证首屏可用，再异步刷新 */
    renderDownloads(FALLBACK.releases);
    renderChangelog(FALLBACK_CHANGELOG);

    // Each feed refreshes independently: one missing file must not freeze all data.
    loadJson('data/releases.json').then(function (data) {
      renderDownloads(data.releases || []);
    }).catch(function () {});
    loadJson('data/changelog.json').then(function (data) {
      renderChangelog(data || []);
    }).catch(function () {});
    loadJson('data/screenshots.json').then(function (data) {
      if (data && data.items) renderScreenshots(data.items);
    }).catch(function () {});
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();
