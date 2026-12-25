import { ref } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessage } from 'element-plus'
import { documentKind, reviewImageImports } from '../documentImport.js'
import { tauriCallSafe, userFacingError } from '../../../core/tauriBridge.js'

export function useEvidenceFolder({ reviewImages } = {}) {
  const outputMode = ref('per_folder')
  const duplexFiles = ref(false)
  const duplexGroups = ref(false)
  const evidenceFolder = ref('')
  const customOutputDir = ref('')
  const evidenceGroups = ref([])
  const scanning = ref(false)
  const building = ref(false)
  const conversionFailures = ref([])
  const groupFailures = ref([])
  const evidenceOutputDir = ref('')
  const outputPaths = ref([])

  async function selectEvidenceOutputDir() {
    if (scanning.value || building.value) return
    const selected = await open({
      title: '选择证据输出文件夹（仅选择文件夹）',
      directory: true,
      multiple: false,
    })
    const dir = Array.isArray(selected) ? selected[0] : selected
    if (dir && !scanning.value && !building.value) customOutputDir.value = dir
  }

  function resetEvidenceOutputDir() {
    if (!scanning.value && !building.value) customOutputDir.value = ''
  }

  function clearEvidenceFiles() {
    if (scanning.value || building.value) return
    evidenceFolder.value = ''
    evidenceGroups.value = []
    conversionFailures.value = []
    groupFailures.value = []
    evidenceOutputDir.value = ''
    outputPaths.value = []
  }

  function clearEvidenceGroup(group) {
    if (scanning.value || building.value) return
    evidenceGroups.value = evidenceGroups.value.filter((item) => item !== group)
    conversionFailures.value = conversionFailures.value.filter((item) =>
      group.id ? item.groupId !== group.id : item.groupName !== group.name,
    )
    groupFailures.value = groupFailures.value.filter((item) =>
      group.id ? item.groupId !== group.id : item.name !== group.name,
    )
    evidenceOutputDir.value = ''
    outputPaths.value = []
  }

  function removeGroupFile(group, index) {
    if (scanning.value || building.value || !group?.files) return
    const [removed] = group.files.splice(index, 1)
    if (removed) {
      conversionFailures.value = conversionFailures.value.filter((item) => item.path !== removed.path)
    }
    if (group.files.length === 0) {
      clearEvidenceGroup(group)
      return
    }
    evidenceOutputDir.value = ''
    outputPaths.value = []
  }

  async function selectEvidenceFolder() {
    if (scanning.value || building.value) return
    const selected = await open({
      title: '选择待整理证据文件夹（仅选择文件夹）',
      directory: true,
    })
    if (!selected || scanning.value || building.value) return
    evidenceFolder.value = selected
    evidenceGroups.value = []
    conversionFailures.value = []
    groupFailures.value = []
    evidenceOutputDir.value = ''
    outputPaths.value = []
    await scanEvidence()
  }

  async function scanEvidence() {
    if (!evidenceFolder.value || scanning.value || building.value) return
    scanning.value = true
    outputPaths.value = []
    evidenceGroups.value = []
    conversionFailures.value = []
    groupFailures.value = []
    evidenceOutputDir.value = ''
    try {
      const result = await tauriCallSafe('scan_evidence_folder', { root: evidenceFolder.value })
      if (result.ok) evidenceGroups.value = result.data.groups || []
      else ElMessage.error(userFacingError(result.error, '扫描失败'))
    } finally {
      scanning.value = false
    }
  }

  async function buildEvidence() {
    if (scanning.value || building.value || !evidenceGroups.value.length) return
    building.value = true
    outputPaths.value = []
    conversionFailures.value = []
    groupFailures.value = []
    evidenceOutputDir.value = ''
    try {
      // Review image batches into a cloned list before starting the backend merge.
      // Cancellation at any group leaves EVERY evidence group completely intact.
      const preparedGroups = evidenceGroups.value.map((group) => ({
        ...group,
        files: [...group.files],
      }))
      for (const group of preparedGroups) {
        if (!group.files.some((file) => documentKind(file.path) === 'image')) continue
        if (!reviewImages) {
          ElMessage.warning('请先确认图片排版')
          return
        }
        let cancelled = false
        const paths = await reviewImageImports(
          group.files.map((file) => file.path),
          async (images) => {
            const targetDir = customOutputDir.value || `${evidenceFolder.value}/_evidence_output`
            const pdf = await reviewImages(images, { outputDir: targetDir })
            if (!pdf) {
              cancelled = true
              throw new Error('cancelled')
            }
            return pdf
          },
        ).catch((error) => {
          if (!cancelled) throw error
          return null
        })
        if (!paths) return
        group.files = paths.map(
          (path) =>
            group.files.find((file) => file.path === path) || {
              path,
              name: path.split(/[/\\]/).at(-1),
              fileType: 'pdf',
              fromImages: true,
            },
        )
      }
      evidenceGroups.value = preparedGroups
      const result = await tauriCallSafe('build_evidence_group_pdfs', {
        args: {
          root: evidenceFolder.value,
          groups: JSON.parse(JSON.stringify(preparedGroups)),
          outputMode: outputMode.value,
          ...(customOutputDir.value ? { outputDir: customOutputDir.value } : {}),
          duplexFiles: duplexFiles.value,
          duplexGroups: outputMode.value === 'all' && duplexGroups.value,
        },
      })
      if (!result.ok) {
        ElMessage.error(userFacingError(result.error, '证据 PDF 生成失败'))
        return
      }
      conversionFailures.value = result.data.failedConversions || []
      groupFailures.value = result.data.failedGroups || []
      const count = result.data.results?.length || 0
      if (!count) {
        ElMessage.warning('未生成任何证据 PDF，请检查文件类型和转换失败详情')
        return
      }
      evidenceOutputDir.value = result.data.evidenceDir || ''
      outputPaths.value = (result.data.results || []).map((item) => item.outputPath).filter(Boolean)
      const message = `已生成 ${count} 份 PDF${groupFailures.value.length ? `，${groupFailures.value.length} 个分组未生成，请查看失败详情` : ''}${conversionFailures.value.length ? `，${conversionFailures.value.length} 个 Word 文件转换失败` : ''}`
      if (conversionFailures.value.length || groupFailures.value.length) ElMessage.warning(message)
      else ElMessage.success(message)
    } catch (error) {
      ElMessage.error(userFacingError(error, '生成失败，文件列表已保留'))
    } finally {
      building.value = false
    }
  }

  async function replaceFailedConversion(failure) {
    if (scanning.value || building.value) return
    const selected = await open({ multiple: false, filters: [{ name: '手动转换后的 PDF', extensions: ['pdf'] }] })
    const path = Array.isArray(selected) ? selected[0] : selected
    if (!path || scanning.value || building.value) return
    const group = evidenceGroups.value.find((group) => group.id === failure.groupId)
    const index = group?.files.findIndex((file) => file.path === failure.path) ?? -1
    if (index < 0) return
    group.files = group.files
      .map((file, position) =>
        position === index
          ? { ...file, sourcePath: failure.path, path, name: path.split(/[\\/]/).at(-1), fileType: 'pdf' }
          : file,
      )
      .filter((file, position) => file.path !== path || position === index)
    conversionFailures.value = conversionFailures.value.filter((item) => item !== failure)
    ElMessage.success('已替换该位置的文件，无需重新扫描；再次生成即可')
  }

  return {
    outputMode,
    duplexFiles,
    duplexGroups,
    evidenceFolder,
    customOutputDir,
    evidenceGroups,
    scanning,
    building,
    conversionFailures,
    groupFailures,
    evidenceOutputDir,
    outputPaths,
    selectEvidenceFolder,
    selectEvidenceOutputDir,
    resetEvidenceOutputDir,
    scanEvidence,
    buildEvidence,
    replaceFailedConversion,
    clearEvidenceFiles,
    clearEvidenceGroup,
    removeGroupFile,
  }
}
