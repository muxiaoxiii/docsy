import { ElMessage } from 'element-plus'
import { openPath, userFacingError } from './tauriBridge.js'

/**
 * 打开本地文件或文件夹，并在桌面端返回失败时给出可读提示。
 */
export async function openPathWithFeedback(path, fallback = '无法打开目标文件或文件夹') {
  if (!path) return null
  const result = await openPath(path)
  if (result && result.ok === false) {
    ElMessage.error(userFacingError(result.error, fallback))
  }
  return result
}
