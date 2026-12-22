const groups = {
  'pdf-tools': [
    ['unlock', 'PDF 解锁', '密码 解密'],
    ['merge', 'PDF 合并', '拼接'],
    ['crop', '裁剪 PDF 页面', '裁边'],
    ['watermark', 'PDF 去水印', '水印 识别 去除 移除'],
    ['extract', '提取 PDF 页面', '抽页'],
    ['compress', 'PDF 压缩', '瘦身'],
    ['split', 'PDF 拆分', '分割'],
    ['anti-ocr', 'PDF 防复制', 'ocr'],
    ['long-slice', '长图处理', '切片 分页 截图'],
  ],
  'evidence-pdf': [
    ['merge', '分项证据合并', '页眉 页码 批注'],
    ['split', '合并证据拆分', '页段'],
    ['scan', '证据扫描', '扫描件'],
  ],
  template: [
    ['build', '制作模板', 'Word 标黄'],
    ['render', '填写模板', 'Excel 批量生成 邮件合并'],
    ['history', '填写历史', '记录'],
    ['settings', '模板设置'],
  ],
  settings: [
    ['update', '应用更新', '版本'],
    ['tools', '外部工具状态', '环境检测 安装 FFmpeg'],
    ['extensions', '浏览器扩展', '网页采集 CLI Chrome'],
    ['menu', '主菜单', '排序 隐藏'],
    ['preferences', '应用设置', 'LibreOffice 路径'],
    ['network', '下载加速', '镜像 网络'],
    ['diagnostics', '系统与环境诊断', '日志'],
  ],
}

export const settingsSections = groups.settings.map(([key, title]) => ({
  key,
  title,
  id: key === 'update' ? 'app-update' : key === 'extensions' ? 'extensions-install' : 'settings-' + key,
}))

const keywords = {
  'markdown-convert': 'Word Excel PowerPoint docx xlsx pptx 公式 图表 粘贴',
  'image-paddler': '照片 拼图 网格 DOCX PDF',
  'video-extract': 'FFmpeg 截帧 选帧 时间戳',
}

export function searchTools(cards, query) {
  const words = query.toLowerCase().trim().split(/\s+/)
  return [...cards, { route: 'settings', title: '设置' }, { route: 'about', title: '关于' }]
    .flatMap(({ route: name, title: group, description }) =>
      (groups[name] || [['', group, [description, keywords[name]].join(' ')]]).map(([key, title, aliases = '']) => ({
        group,
        title,
        aliases,
        to: name === 'pdf-tools' ? { name, params: { tab: key } } : key ? { name, query: { section: key } } : { name },
      })),
    )
    .filter(({ group, title, aliases }) =>
      words.every((word) => (group + title + aliases).toLowerCase().replace(/\s+/g, '').includes(word)),
    )
}
