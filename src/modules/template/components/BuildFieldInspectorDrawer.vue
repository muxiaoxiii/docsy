<template>
  <el-drawer
    :model-value="Boolean(row)"
    :title="row ? `字段设置 · ${row.name || row.text || '未命名'}` : '字段设置'"
    size="420px"
    append-to-body
    @update:model-value="(open) => !open && emit('close')"
  >
    <div v-if="row" class="inspector-body">
      <div class="inspector-source-card">
        <span class="inspector-source-label">Word 原文片段</span>
        <strong class="inspector-source-text">{{ row.text || '（空）' }}</strong>
        <span class="inspector-relation">{{ relationSummary }}</span>
      </div>

      <el-form label-position="top" size="small" class="inspector-form">
        <!-- Core settings -->
        <template v-if="usage === 'field'">
          <el-form-item label="字段名（填写页名称与唯一标识）">
            <el-input
              :model-value="row.name"
              placeholder="如 法院、原告、案号"
              @update:model-value="onNameChange"
            />
          </el-form-item>

          <el-form-item label="显示名（可选，留空同字段名）">
            <el-input
              :model-value="row.label"
              placeholder="填写页展示的友好名称"
              @update:model-value="onLabelChange"
            />
          </el-form-item>

          <div class="inspector-switches">
            <el-checkbox
              v-if="!isMarkerType(row.type)"
              :model-value="Boolean(row.required)"
              @update:model-value="setField('required', $event)"
            >
              设为必填字段
            </el-checkbox>
            <el-checkbox
              v-if="!isMarkerType(row.type) && row.type !== 'reference'"
              :model-value="Boolean(row.multiple)"
              @update:model-value="setField('multiple', $event)"
            >
              允许多项（如多名原告/律师）
            </el-checkbox>
          </div>

          <template v-if="row.multiple">
            <el-form-item label="多项连接符（留空则跟随全局设置）">
              <el-input
                :model-value="row.itemSeparator"
                placeholder="留空默认使用全局连接符（、）"
                @update:model-value="setField('itemSeparator', $event)"
              />
            </el-form-item>
            <el-form-item label="逐项前后缀模式">
              <el-checkbox
                :model-value="Boolean(row.repeatPrefix)"
                @update:model-value="setField('repeatPrefix', $event)"
              >
                每一项使用独立前缀
              </el-checkbox>
              <el-checkbox
                :model-value="Boolean(row.repeatSuffix)"
                @update:model-value="setField('repeatSuffix', $event)"
              >
                每一项使用独立后缀
              </el-checkbox>
            </el-form-item>
          </template>

          <el-form-item v-if="row.type === 'date'" label="日期输出格式">
            <el-select
              :model-value="row.dateFormat || 'iso'"
              style="width: 100%"
              @update:model-value="setField('dateFormat', $event)"
            >
              <el-option v-for="item in dateFormatOptions" :key="item.value" :label="item.label" :value="item.value" />
            </el-select>
          </el-form-item>

          <template v-if="row.type === 'reference'">
            <el-form-item label="引用来源">
              <el-select
                :model-value="row.referenceSourceKey"
                filterable
                style="width: 100%"
                @update:model-value="onReferenceKeyChange"
              >
                <el-option v-for="item in referenceSourceOptions" :key="item.key" :label="item.label" :value="item.key" />
              </el-select>
            </el-form-item>
            <p class="setting-caption">选择“填写时选择”可在填表页按案件动态指定来源；选择具体字段则自动实时同步。</p>
          </template>

          <template v-if="row.type === 'select'">
            <el-form-item label="下拉选项">
              <div class="select-options-editor">
                <div v-for="(opt, optIdx) in row.selectOptions || []" :key="optIdx" class="select-option-row">
                  <el-input
                    :model-value="opt.label"
                    size="small"
                    placeholder="选项文本"
                    @update:model-value="(val) => updateSelectOption(optIdx, 'label', val)"
                  />
                  <el-input
                    :model-value="opt.checkedText"
                    size="small"
                    placeholder="输出值（留空同文本）"
                    @update:model-value="(val) => updateSelectOption(optIdx, 'checkedText', val)"
                  />
                  <el-button size="small" text type="danger" @click="removeSelectOption(optIdx)">删除</el-button>
                </div>
                <el-button size="small" @click="emit('add-select-option', row)">+ 添加选项</el-button>
              </div>
            </el-form-item>
          </template>

          <template v-if="isMarkerType(row.type)">
            <el-form-item label="选项显示名">
              <el-input :model-value="row.optionLabel" @update:model-value="setField('optionLabel', $event)" />
            </el-form-item>
            <div class="symbol-grid">
              <el-form-item label="选中符号">
                <el-select
                  :model-value="row.checkedText"
                  allow-create
                  filterable
                  @update:model-value="setField('checkedText', $event)"
                >
                  <el-option v-for="item in checkedSymbolOptions" :key="item" :label="item" :value="item" />
                </el-select>
              </el-form-item>
              <el-form-item label="未选符号">
                <el-select
                  :model-value="row.uncheckedText"
                  allow-create
                  filterable
                  @update:model-value="setField('uncheckedText', $event)"
                >
                  <el-option v-for="item in uncheckedSymbolOptions" :key="item" :label="item" :value="item" />
                </el-select>
              </el-form-item>
            </div>
            <el-form-item label="同组勾选成员">
              <el-select
                :model-value="markerGroupMembers"
                multiple
                filterable
                collapse-tags
                collapse-tags-tooltip
                style="width: 100%"
                @change="(members) => emit('apply-marker-group-members', row, members)"
              >
                <el-option v-for="item in markerRowOptions" :key="item.rowId" :label="item.label" :value="item.rowId" />
              </el-select>
              <el-button size="small" style="margin-top: 8px" @click="emit('sync-marker-symbols', row)">
                将选中/未选符号同步到同组
              </el-button>
            </el-form-item>
          </template>
        </template>

        <!-- Prefix / Suffix target -->
        <template v-if="usage === 'prefix' || usage === 'suffix'">
          <el-form-item :label="usage === 'prefix' ? '前缀文字' : '后缀文字'">
            <el-input :model-value="row.text" @update:model-value="setField('text', $event)" />
          </el-form-item>
          <el-form-item label="归属字段">
            <el-select
              :model-value="row.name"
              filterable
              allow-create
              style="width: 100%"
              @update:model-value="onStructureTargetChange"
            >
              <el-option v-for="name in fieldNameOptions" :key="name" :label="name" :value="name" />
            </el-select>
          </el-form-item>
          <el-alert
            :title="usage === 'prefix' ? '归属字段留空时，此前缀自动随字段移除。' : '归属字段留空时，此后缀自动随字段移除。'"
            type="info"
            show-icon
            :closable="false"
          />
        </template>

        <!-- Advanced rules (progressive disclosure) -->
        <el-collapse v-if="usage === 'field'" v-model="advancedOpen" class="inspector-advanced">
          <el-collapse-item title="高级规则（通用字段名、分组、空值前后缀）" name="advanced">
            <el-form-item label="通用字段名（跨模板历史共享）">
              <el-input
                :model-value="row.semanticKey"
                :placeholder="`默认跟随字段名：${row.name || '未命名'}`"
                @update:model-value="setField('semanticKey', $event)"
              />
            </el-form-item>

            <el-form-item label="上位分组（限定引用候选与批量规则）">
              <div class="group-rule-editor">
                <el-input
                  :model-value="row.groupName"
                  placeholder="如 当事人、代理人"
                  @update:model-value="setField('groupName', $event)"
                />
                <el-button v-if="row.groupName?.trim()" size="small" @click="emit('sync-group-rules', row)">
                  同步同组
                </el-button>
              </div>
            </el-form-item>

            <el-form-item v-if="isMarkerType(row.type)" label="选项 ID（内部键名）">
              <el-input :model-value="row.optionId" @update:model-value="setField('optionId', $event)" />
            </el-form-item>

            <template v-if="!isMarkerType(row.type) && row.type !== 'reference'">
              <el-form-item label="空值处理规则">
                <el-checkbox
                  :model-value="Boolean(row.optionalWhenEmpty)"
                  @update:model-value="setField('optionalWhenEmpty', $event)"
                >
                  字段为空时自动删除周围前缀/后缀
                </el-checkbox>
              </el-form-item>
              <template v-if="row.optionalWhenEmpty">
                <el-form-item label="生效范围">
                  <el-select
                    :model-value="row.optionalScope || 'position'"
                    style="width: 100%"
                    @update:model-value="setField('optionalScope', $event)"
                  >
                    <el-option label="仅当前位置" value="position" />
                    <el-option label="全部同名位置" value="field" />
                  </el-select>
                </el-form-item>
                <div class="symbol-grid">
                  <el-form-item label="空值前缀">
                    <el-input
                      :model-value="row.optionalPrefix"
                      placeholder="如 原告、（案号："
                      @update:model-value="setField('optionalPrefix', $event)"
                    />
                  </el-form-item>
                  <el-form-item label="空值后缀">
                    <el-input
                      :model-value="row.optionalSuffix"
                      placeholder="如 律师、）"
                      @update:model-value="setField('optionalSuffix', $event)"
                    />
                  </el-form-item>
                </div>
              </template>
            </template>
          </el-collapse-item>
        </el-collapse>
      </el-form>
    </div>
  </el-drawer>
</template>

<script setup>
import { computed, ref } from 'vue'
import {
  checkedSymbolOptions,
  isMarkerType,
  rowUsage,
  uncheckedSymbolOptions,
} from '../composables/fieldRowUtils.js'

const props = defineProps({
  row: { type: Object, default: null },
  relationSummary: { type: String, default: '' },
  fieldNameOptions: { type: Array, default: () => [] },
  markerRowOptions: { type: Array, default: () => [] },
  markerGroupMembers: { type: Array, default: () => [] },
  referenceSourceOptions: { type: Array, default: () => [] },
})

const emit = defineEmits([
  'close',
  'update-row-prop',
  'name-input',
  'structure-target-name-change',
  'sync-reference-source-from-key',
  'sync-marker-symbols',
  'apply-marker-group-members',
  'add-select-option',
  'sync-group-rules',
])

const advancedOpen = ref([])
const usage = computed(() => rowUsage(props.row))

const dateFormatOptions = [
  { value: 'iso', label: '数字 2026-08-05' },
  { value: 'cn', label: '中文 2026年8月5日' },
  { value: 'cn_full', label: '中文大写 二零二六年八月五日' },
  { value: 'en_long', label: '英文 August 5, 2026' },
  { value: 'en_short', label: '英文缩写 Aug. 5, 2026' },
  { value: 'en_dmy', label: '英文日优先 5 August 2026' },
  { value: 'en_ordinal', label: '英文序数 2026 August 5th' },
  { value: 'blank', label: '留空 年月日手写' },
]

function setField(key, value) {
  if (!props.row) return
  emit('update-row-prop', props.row, key, value)
}

function onNameChange(value) {
  if (!props.row) return
  emit('update-row-prop', props.row, 'name', value)
  emit('name-input', props.row)
}

function onLabelChange(value) {
  if (!props.row) return
  emit('update-row-prop', props.row, 'label', value)
  if (!props.row._nameManuallySet) {
    emit('update-row-prop', props.row, 'name', value)
  }
}

function onReferenceKeyChange(value) {
  if (!props.row) return
  emit('update-row-prop', props.row, 'referenceSourceKey', value)
  emit('sync-reference-source-from-key', props.row)
}

function onStructureTargetChange(value) {
  if (!props.row) return
  emit('update-row-prop', props.row, 'name', value)
  emit('structure-target-name-change', props.row)
}

function updateSelectOption(idx, key, value) {
  if (!props.row) return
  const next = (props.row.selectOptions || []).map((opt, i) => (i === idx ? { ...opt, [key]: value } : opt))
  emit('update-row-prop', props.row, 'selectOptions', next)
}

function removeSelectOption(idx) {
  if (!props.row) return
  const next = (props.row.selectOptions || []).filter((_, i) => i !== idx)
  emit('update-row-prop', props.row, 'selectOptions', next)
}
</script>

<style scoped>
.inspector-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.inspector-source-card {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 10px 12px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.inspector-source-label {
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.inspector-source-text {
  font-size: 13px;
  color: var(--docsy-text-strong);
  word-break: break-word;
}

.inspector-relation {
  font-size: 12px;
  color: var(--docsy-primary);
}

.inspector-switches {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-bottom: 12px;
}

.symbol-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

.select-options-editor {
  display: flex;
  flex-direction: column;
  gap: 6px;
  width: 100%;
}

.select-option-row {
  display: grid;
  grid-template-columns: 1fr 1fr auto;
  gap: 6px;
  align-items: center;
}

.group-rule-editor {
  display: flex;
  gap: 6px;
  width: 100%;
}

.inspector-advanced {
  margin-top: 8px;
  border-top: 1px solid var(--docsy-border-subtle);
}

.setting-caption {
  margin: 0 0 10px;
  font-size: 12px;
  color: var(--docsy-text-muted);
  line-height: 1.5;
}
</style>
