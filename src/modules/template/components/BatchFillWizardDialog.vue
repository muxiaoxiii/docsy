<template>
  <el-dialog
    :model-value="visible"
    title="批量填写向导"
    width="min(760px, 94vw)"
    append-to-body
    :close-on-click-modal="!processing"
    @update:model-value="$emit('update:visible', $event)"
  >
    <div class="wizard-shell">
      <el-steps :active="step" align-center finish-status="success" class="wizard-steps">
        <el-step title="导出数据表" />
        <el-step title="校验 Excel" />
        <el-step title="批量生成" />
      </el-steps>

      <!-- Step 0: Export Excel -->
      <div v-if="step === 0" class="wizard-stage">
        <div class="wizard-guide-card">
          <h4>第一步：导出配套 Excel 数据表</h4>
          <ul>
            <li>导出表格第 2 行为填写说明，第 3 行为字段表头（请勿修改隐藏第 1 行与表头）。</li>
            <li>相同「记录编号」的连续多行属于同一份文书，多项字段（如多名当事人）可纵向续行填写。</li>
            <li>「是否生成」列填“否”可跳过该条记录，其续行会自动一并跳过，不会串入其他案件。</li>
          </ul>
        </div>

        <div class="wizard-privacy-box">
          <el-checkbox
            :model-value="includeSample"
            @update:model-value="$emit('update:includeSample', $event)"
          >
            附带当前表单已填内容作为示例行（默认不勾选，避免带出客户隐私数据）
          </el-checkbox>
        </div>

        <div class="wizard-stage-actions">
          <el-button type="primary" :loading="processing" @click="$emit('export', includeSample)">
            {{ includeSample ? '导出含示例数据表 (.xlsx)' : '导出空白数据表 (.xlsx)' }}
          </el-button>
          <el-button @click="$emit('update:step', 1)">我已有填好的 Excel，下一步 →</el-button>
        </div>
      </div>

      <!-- Step 1: Pick & Validate Excel -->
      <div v-else-if="step === 1" class="wizard-stage">
        <div class="wizard-pick-row">
          <el-button type="primary" plain :loading="validating" @click="$emit('pick-and-validate')">
            {{ xlsxPath ? '重新选择 Excel 文件' : '选择已填写的 Excel (.xlsx)' }}
          </el-button>
          <span v-if="xlsxPath" class="picked-file-name" :title="xlsxPath">{{ shortPath }}</span>
        </div>

        <template v-if="validation">
          <div class="validation-kpis">
            <div class="kpi-chip">
              <span>总记录</span>
              <strong>{{ validation.totalRows }}</strong>
            </div>
            <div class="kpi-chip is-success">
              <span>可生成</span>
              <strong>{{ validation.validRows }}</strong>
            </div>
            <div class="kpi-chip" :class="{ 'is-danger': validation.errors?.length }">
              <span>错误</span>
              <strong>{{ validation.errors?.length || 0 }}</strong>
            </div>
            <div class="kpi-chip" :class="{ 'is-warning': validation.warnings?.length }">
              <span>提示/警告</span>
              <strong>{{ validation.warnings?.length || 0 }}</strong>
            </div>
          </div>

          <el-alert
            v-if="!validation.templateIdMatch"
            title="Excel 模板 ID 与当前模板不一致，已自动按字段名称回退匹配"
            type="warning"
            show-icon
            :closable="false"
          />

          <div v-if="validation.errors?.length" class="validation-table-box">
            <div class="validation-table-title is-danger">阻断与行级错误（{{ validation.errors.length }}）</div>
            <el-table :data="validation.errors" size="small" border max-height="190">
              <el-table-column label="行号" width="76">
                <template #default="{ row }">{{ row.row > 0 ? `第 ${row.row + 1} 行` : '表头' }}</template>
              </el-table-column>
              <el-table-column prop="fieldName" label="字段" width="130" show-overflow-tooltip />
              <el-table-column prop="message" label="原因" min-width="240" />
            </el-table>
          </div>

          <div v-if="validation.warnings?.length" class="validation-table-box">
            <div class="validation-table-title is-warning">警告提示（{{ validation.warnings.length }}）</div>
            <el-table :data="validation.warnings" size="small" border max-height="140">
              <el-table-column prop="fieldName" label="列 / 项目" width="130" show-overflow-tooltip />
              <el-table-column prop="message" label="说明" min-width="240" />
            </el-table>
          </div>

          <div class="pattern-row">
            <span class="pattern-label">自定义输出文件名（可选，留空沿用模板默认命名规则）</span>
            <el-input
              :model-value="namePattern"
              size="small"
              clearable
              placeholder="例如：{模板名}-{原告}-{序号01}"
              @update:model-value="$emit('update:namePattern', $event)"
            />
          </div>
        </template>
      </div>

      <!-- Step 2: Live Progress & Completion Summary -->
      <div v-else class="wizard-stage">
        <div v-if="progress.active" class="wizard-progress-box">
          <strong>正在批量生成 Word 文书…</strong>
          <el-progress :percentage="progress.percent" :stroke-width="10" status="success" />
          <div class="progress-meta">
            <span>已完成 {{ progress.done }} / {{ progress.total || '?' }} 份</span>
            <el-button
              size="small"
              type="danger"
              plain
              :loading="progress.cancelling"
              @click="$emit('cancel-render')"
            >
              {{ progress.cancelling ? '正在取消…' : '取消生成' }}
            </el-button>
          </div>
        </div>

        <template v-else>
          <el-result
            :icon="completeResult.failed ? 'warning' : 'success'"
            :title="`成功生成 ${completeResult.success} 份文书`"
            :sub-title="completeResult.failed ? `其中 ${completeResult.failed} 份生成失败，详情见下方` : '全部生成完成'"
          />

          <div v-if="completeResult.outputDir" class="complete-dir-bar">
            <span>输出目录</span>
            <code>{{ completeResult.outputDir }}</code>
            <el-button size="small" type="primary" plain @click="$emit('open-output-dir')">打开文件夹</el-button>
          </div>

          <div v-if="completeResult.errors?.length" class="validation-table-box">
            <div class="validation-table-title is-danger">失败明细（{{ completeResult.errors.length }}）</div>
            <el-table :data="completeResult.errors" size="small" border max-height="170">
              <el-table-column label="Excel 行" width="84">
                <template #default="{ row }">第 {{ (row.row || 0) + 1 }} 行</template>
              </el-table-column>
              <el-table-column prop="message" label="失败原因" min-width="260" />
            </el-table>
          </div>
        </template>
      </div>
    </div>

    <template #footer>
      <div class="wizard-footer">
        <el-button v-if="step > 0 && !progress.active" @click="$emit('update:step', step - 1)">上一步</el-button>
        <div class="wizard-footer-right">
          <el-button :disabled="progress.active" @click="$emit('update:visible', false)">关闭</el-button>
          <el-button
            v-if="step === 1"
            type="primary"
            :disabled="!validation || !validation.validRows || processing"
            :loading="processing"
            @click="$emit('run-render', true)"
          >
            {{ validation?.errors?.length ? `跳过错误行并生成 ${validation.validRows} 份` : `选择目录并生成 ${validation?.validRows || 0} 份` }}
          </el-button>
          <el-button
            v-if="step === 2 && !progress.active && completeResult.rows?.length"
            type="primary"
            :disabled="completeDataSaved"
            @click="$emit('open-save-history')"
          >
            {{ completeDataSaved ? '已存入模板历史' : `保存 ${completeResult.rows.length} 条到模板历史` }}
          </el-button>
        </div>
      </div>
    </template>
  </el-dialog>
</template>

<script setup>
import { computed } from 'vue'
import { fileName } from '../../../core/filePath.js'

const props = defineProps({
  visible: { type: Boolean, default: false },
  step: { type: Number, default: 0 },
  includeSample: { type: Boolean, default: false },
  xlsxPath: { type: String, default: '' },
  validating: { type: Boolean, default: false },
  validation: { type: Object, default: null },
  namePattern: { type: String, default: '' },
  processing: { type: Boolean, default: false },
  progress: {
    type: Object,
    default: () => ({ active: false, done: 0, total: 0, percent: 0, cancelling: false }),
  },
  completeResult: {
    type: Object,
    default: () => ({ success: 0, failed: 0, outputDir: '', rows: [], errors: [] }),
  },
  completeDataSaved: { type: Boolean, default: false },
})

defineEmits([
  'update:visible',
  'update:step',
  'update:includeSample',
  'update:namePattern',
  'export',
  'pick-and-validate',
  'run-render',
  'cancel-render',
  'open-output-dir',
  'open-save-history',
])

const shortPath = computed(() => fileName(props.xlsxPath))
</script>

<style scoped>
.wizard-shell {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.wizard-steps {
  padding: 4px 0 8px;
}

.wizard-stage {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.wizard-guide-card {
  padding: 14px 16px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.wizard-guide-card h4 {
  margin: 0 0 8px;
  font-size: 14px;
  color: var(--docsy-text-strong);
}

.wizard-guide-card ul {
  margin: 0;
  padding-left: 18px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 12.5px;
  color: var(--docsy-text-muted);
}

.wizard-privacy-box {
  padding: 10px 12px;
  border-radius: var(--docsy-radius);
  border: 1px dashed var(--docsy-border-subtle);
}

.wizard-stage-actions,
.wizard-pick-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.picked-file-name {
  font-size: 12.5px;
  color: var(--docsy-text-strong);
  font-weight: 500;
}

.validation-kpis {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 8px;
}

.kpi-chip {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 8px 12px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.kpi-chip span {
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.kpi-chip strong {
  font-size: 18px;
  color: var(--docsy-text-strong);
}

.kpi-chip.is-success strong {
  color: var(--docsy-success);
}

.kpi-chip.is-danger strong {
  color: var(--docsy-danger);
}

.kpi-chip.is-warning strong {
  color: var(--docsy-warning);
}

.validation-table-box {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.validation-table-title {
  font-size: 12px;
  font-weight: 600;
}

.validation-table-title.is-danger {
  color: var(--docsy-danger);
}

.validation-table-title.is-warning {
  color: var(--docsy-warning);
}

.pattern-row {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.pattern-label {
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.wizard-progress-box {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 20px 16px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.progress-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12.5px;
  color: var(--docsy-text-muted);
}

.complete-dir-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
  font-size: 12px;
}

.complete-dir-bar code {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wizard-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.wizard-footer-right {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  margin-left: auto;
}
</style>
