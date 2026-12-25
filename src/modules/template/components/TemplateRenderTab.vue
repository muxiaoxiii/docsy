<template>
  <section class="render-workspace">
    <!-- Collapsible Searchable Template Library Sidebar -->
    <TemplateLibrarySidebar
      :templates="templateLibrary"
      :active-path="templatePath"
      :loading="templateLibraryLoading"
      :disabled="rendering || batchProcessing"
      :search="templateLibrarySearch"
      :collapsed="libraryCollapsed && Boolean(templateManifest)"
      :has-active-template="Boolean(templateManifest)"
      @update:search="$emit('update:templateLibrarySearch', $event)"
      @select="handleSelectLibraryItem"
      @edit="$emit('edit-template', $event)"
      @delete="$emit('delete-template', $event)"
      @toggle-pin="$emit('toggle-pin-template', $event)"
      @select-package="$emit('select-template-package')"
      @refresh="$emit('load-template-library')"
      @toggle-collapse="libraryCollapsed = !libraryCollapsed"
    />

    <!-- Active Template Fill & Live Preview Workbench -->
    <div v-if="templateManifest" class="fill-main-shell">
      <div class="fill-command-bar">
        <div class="active-template-heading">
          <div class="heading-title-row">
            <span class="active-template-label">正在填写</span>
            <h3>{{ templateManifest.template?.name || templateManifest.name }}</h3>
          </div>
          <p>
            已填 {{ filledFieldCount }} / {{ editableFieldCount }}
            <span v-if="requiredFieldCount"> · 必填 {{ filledRequiredCount }} / {{ requiredFieldCount }}</span>
            <span v-if="filenamePreview" class="filename-inline" :title="filenamePreview">
              · 输出：<strong>{{ filenamePreview }}</strong>
            </span>
          </p>
        </div>

        <div class="fill-command-actions">
          <el-input
            :model-value="fieldSearch"
            size="small"
            clearable
            placeholder="搜索字段"
            class="field-search-input"
            @update:model-value="$emit('update:fieldSearch', $event)"
          />
          <el-checkbox
            :model-value="onlyUnfilledRequired"
            size="small"
            @update:model-value="$emit('update:onlyUnfilledRequired', $event)"
          >
            未填必填<template v-if="unfilledRequiredCount"> ({{ unfilledRequiredCount }})</template>
          </el-checkbox>
          <el-button size="small" :disabled="rendering || batchProcessing" @click="$emit('reset-form')">
            清空
          </el-button>
          <el-button size="small" @click="$emit('toggle-fill-preview')">
            {{ fillPreviewVisible ? '收起预览' : '文档预览' }}
          </el-button>
          <el-button
            size="small"
            :loading="batchProcessing"
            :disabled="rendering || batchProcessing"
            @click="$emit('batch-command', 'wizard')"
          >
            批量填写
          </el-button>
          <el-button
            size="small"
            type="primary"
            :loading="rendering"
            :disabled="batchProcessing"
            @click="$emit('render-template')"
          >
            生成 Word
          </el-button>
          <el-button v-if="renderedOutputPath" size="small" :title="renderedOutputPath" @click="$emit('open-output')">
            打开文件
          </el-button>
          <el-button
            v-if="renderedOutputPath"
            size="small"
            :title="renderedOutputPath"
            @click="$emit('open-output-dir')"
          >
            打开目录
          </el-button>
          <FileContinueMenu
            v-if="renderedOutputPath"
            :paths="[renderedOutputPath]"
            source="文书模板"
            :disabled="rendering || batchProcessing"
          />
        </div>
      </div>

      <div class="fill-progress-track" aria-hidden="true">
        <span :style="{ width: `${fillProgressPercent}%` }"></span>
      </div>

      <!-- One-click Associated History Suggestion Banner -->
      <div v-if="pendingAssociationCount > 0" class="assoc-banner">
        <span>根据当前已填内容，匹配到 <strong>{{ pendingAssociationCount }}</strong> 个历史关联字段可自动补全</span>
        <el-button size="small" type="primary" plain @click="$emit('apply-all-associations')">
          一键套用关联历史
        </el-button>
      </div>

      <div class="fill-workbench" :class="{ 'with-preview': fillPreviewVisible }">
        <!-- Left / Center: Responsive Form Grid -->
        <div ref="formScrollRef" class="field-editor-column" :inert="rendering || batchProcessing">
          <div class="template-form-grid">
            <section
              v-for="field in primaryEntries"
              :key="`${field.id}#${field.posIndex ?? 0}`"
              :data-field-card-key="fieldFormKey(field)"
              class="fill-field-card"
              :class="{
                'is-wide': isWideField(field),
                'is-filled': !isEmptyValue(getEntryValue(field)),
                'is-active': activeFillFieldKey === fieldFormKey(field),
              }"
              @focusin="$emit('update:activeFillFieldKey', fieldFormKey(field))"
              @click="$emit('update:activeFillFieldKey', fieldFormKey(field))"
            >
              <div class="fill-field-header">
                <strong class="field-name" :title="fillFieldLabel(field)">{{ fillFieldLabel(field) }}</strong>
                <em v-if="field.required" class="required-dot">必填</em>
                <span v-if="hasSlotTypeOverride(field)" class="override-badge">本次临时覆盖</span>
                <span v-if="field.posIndex > 0" class="pos-badge">位置 {{ field.posIndex + 1 }}</span>

                <el-popover placement="bottom-end" trigger="click" width="290">
                  <template #reference>
                    <button class="field-more-button" type="button" title="字段选项与临时调整" @click.stop>…</button>
                  </template>
                  <div class="fill-structure-editor">
                    <strong>{{ fillFieldLabel(field) }}</strong>

                    <div class="setting-group">
                      <span class="setting-badge is-session">仅本次生效</span>
                      <div class="setting-row">
                        <span class="setting-label">输入类型</span>
                        <div class="type-override-pair">
                          <el-select
                            :model-value="typeGroupOf(effectiveFieldType(field))"
                            size="small"
                            teleported
                            @update:model-value="(group) => onFieldTypeGroupChange(field, group)"
                          >
                            <el-option
                              v-for="item in fieldTypeOverrideGroups"
                              :key="item.value"
                              :value="item.value"
                              :label="item.label"
                            />
                          </el-select>
                          <el-select
                            v-if="typeGroupSubOptions(effectiveFieldType(field))"
                            :model-value="effectiveFieldType(field)"
                            size="small"
                            teleported
                            @update:model-value="(type) => $emit('set-field-type-override', field, type)"
                          >
                            <el-option
                              v-for="sub in typeGroupSubOptions(effectiveFieldType(field))"
                              :key="sub.value"
                              :value="sub.value"
                              :label="sub.label"
                            />
                          </el-select>
                        </div>
                      </div>
                      <template v-if="fieldIsMultiple(field)">
                        <el-input
                          :model-value="getStructureOverride(field).itemSeparator"
                          size="small"
                          placeholder="留空跟随全局连接符"
                          @input="(val) => setStructureOverride(field, 'itemSeparator', val)"
                        >
                          <template #prepend>连接符</template>
                        </el-input>
                      </template>
                    </div>

                    <div v-if="isReferenceablePosition(field) || effectiveFieldType(field) === 'date'" class="setting-group">
                      <span class="setting-badge is-persist">保存到模板</span>
                      <div v-if="isReferenceablePosition(field)" class="setting-row">
                        <span class="setting-label">固定引用来源</span>
                        <el-select
                          :model-value="getSavedReferenceKey(field)"
                          filterable
                          clearable
                          placeholder="默认（自动）"
                          size="small"
                          teleported
                          @update:model-value="(key) => $emit('save-field-reference', field, key || '')"
                        >
                          <el-option
                            v-for="item in referenceFillOptions(field)"
                            :key="item.key"
                            :label="item.label"
                            :value="item.key"
                          />
                        </el-select>
                      </div>
                      <div v-if="effectiveFieldType(field) === 'date'" class="setting-row">
                        <span class="setting-label">日期输出格式</span>
                        <el-select
                          :model-value="field.dateFormat || 'iso'"
                          size="small"
                          teleported
                          @update:model-value="(fmt) => $emit('save-field-date-format', field, fmt)"
                        >
                          <el-option
                            v-for="item in dateFormatOptions"
                            :key="item.value"
                            :label="item.label"
                            :value="item.value"
                          />
                        </el-select>
                      </div>
                    </div>
                  </div>
                </el-popover>
              </div>

              <div class="fill-field-body">
                <!-- Overall prefix / suffix inline override -->
                <div v-if="hasOverallStructure(field)" class="fill-structure-inline">
                  <el-input
                    v-if="hasOverallPrefix(field)"
                    :model-value="getStructureOverride(field).prefix"
                    size="small"
                    placeholder="前缀"
                    @input="(val) => setStructureOverride(field, 'prefix', val)"
                  >
                    <template #prepend>前缀</template>
                  </el-input>
                  <el-input
                    v-if="hasOverallSuffix(field)"
                    :model-value="getStructureOverride(field).suffix"
                    size="small"
                    placeholder="后缀"
                    @input="(val) => setStructureOverride(field, 'suffix', val)"
                  >
                    <template #prepend>后缀</template>
                  </el-input>
                </div>

                <!-- Date -->
                <div v-if="!fieldIsMultiple(field) && effectiveFieldType(field) === 'date'" class="date-fill-row">
                  <el-date-picker
                    v-if="getEntryValue(field) !== '留空'"
                    :model-value="getEntryValue(field)"
                    size="small"
                    type="date"
                    value-format="YYYY-MM-DD"
                    style="flex: 1"
                    @update:model-value="setEntryValue(field, $event)"
                  />
                  <span v-else class="date-blank-text">留空（手写占位）</span>
                  <el-button size="small" plain @click="toggleDateBlank(field)">
                    {{ getEntryValue(field) === '留空' ? '输入日期' : '留空' }}
                  </el-button>
                </div>

                <!-- Checkbox / Radio / Checkbox Group -->
                <el-checkbox
                  v-else-if="effectiveFieldType(field) === 'checkbox'"
                  :model-value="getEntryValue(field)"
                  @update:model-value="setEntryValue(field, $event)"
                >
                  {{ field.options?.[0]?.label || '选中' }}
                </el-checkbox>

                <el-radio-group
                  v-else-if="effectiveFieldType(field) === 'radio_group'"
                  :model-value="getEntryValue(field)"
                  @update:model-value="setEntryValue(field, $event)"
                >
                  <el-radio v-for="option in field.options" :key="option.id" :value="option.id">
                    {{ option.label }}
                  </el-radio>
                </el-radio-group>

                <el-checkbox-group
                  v-else-if="effectiveFieldType(field) === 'checkbox_group'"
                  :model-value="getEntryValue(field)"
                  @update:model-value="setEntryValue(field, $event)"
                >
                  <el-checkbox v-for="option in field.options" :key="option.id" :value="option.id" :label="option.id">
                    {{ option.label }}
                  </el-checkbox>
                </el-checkbox-group>

                <!-- Party list / Multiple items -->
                <div v-else-if="fieldIsMultiple(field)" class="party-list-editor">
                  <div
                    v-for="(item, index) in getPartyListRows(field)"
                    :key="index"
                    class="party-list-row"
                  >
                    <span class="party-order">{{ index + 1 }}</span>
                    <el-input
                      v-if="multiShowsPrefix(field)"
                      v-model="item.prefix"
                      size="small"
                      placeholder="前缀"
                      class="party-affix-input"
                      @input="() => commitPartyTempRow(field)"
                    />
                    <el-select
                      v-if="effectiveFieldType(field) === 'select'"
                      v-model="item.text"
                      size="small"
                      filterable
                      allow-create
                      default-first-option
                      placeholder="选择或输入"
                      class="party-main-input"
                      @change="() => commitPartyTempRow(field)"
                    >
                      <el-option v-for="opt in selectFieldOptions(field)" :key="opt.value" :label="opt.label" :value="opt.value" />
                    </el-select>
                    <el-date-picker
                      v-else-if="effectiveFieldType(field) === 'date'"
                      v-model="item.text"
                      size="small"
                      type="date"
                      value-format="YYYY-MM-DD"
                      class="party-main-input"
                      @change="() => commitPartyTempRow(field)"
                    />
                    <el-autocomplete
                      v-else
                      v-model="item.text"
                      size="small"
                      placeholder="输入名称"
                      class="party-main-input"
                      :fetch-suggestions="(query, cb) => $emit('complete-field', field, query, cb)"
                      @input="
                        () => {
                          commitPartyTempRow(field)
                          $emit('schedule-history-refresh')
                        }
                      "
                    />
                    <el-select
                      v-if="multiShowsSuffix(field)"
                      v-model="item.suffix"
                      size="small"
                      filterable
                      allow-create
                      default-first-option
                      placeholder="后缀"
                      class="party-affix-input"
                      @change="
                        () => {
                          commitPartyTempRow(field)
                          $emit('schedule-history-refresh')
                        }
                      "
                    >
                      <el-option v-for="suffix in partySuffixOptions(field)" :key="suffix" :label="suffix" :value="suffix" />
                    </el-select>
                    <div class="party-row-actions">
                      <el-button size="small" text :disabled="index === 0" @click="$emit('move-party-item', field, index, -1)">↑</el-button>
                      <el-button
                        size="small"
                        text
                        :disabled="index === getPartyListRows(field).length - 1"
                        @click="$emit('move-party-item', field, index, 1)"
                      >
                        ↓
                      </el-button>
                      <el-button size="small" text type="danger" @click="$emit('remove-party-item', field, index)">×</el-button>
                    </div>
                  </div>
                  <div class="party-list-footer">
                    <el-button size="small" plain @click="$emit('add-party-item', field)">+ 添加一项</el-button>
                    <span class="party-sep-hint">
                      连接符：{{ getStructureOverride(field).itemSeparator || field.itemSeparator || '全局默认' }}
                    </span>
                  </div>
                </div>

                <!-- Reference -->
                <div v-else-if="effectiveFieldType(field) === 'reference'" class="reference-fill-editor">
                  <el-select
                    :model-value="getReferenceSelection(field)"
                    size="small"
                    filterable
                    clearable
                    style="width: 100%"
                    :placeholder="followerReferenceLabel(field)"
                    @update:model-value="$emit('reference-selection-change', field, $event)"
                  >
                    <el-option
                      v-for="item in referenceFillOptions(field)"
                      :key="item.key"
                      :label="item.label"
                      :value="item.key"
                    />
                  </el-select>
                  <div v-if="referenceResolvedPreview(field)" class="reference-live-preview">
                    当前解析值：{{ referenceResolvedPreview(field) }}
                  </div>
                </div>

                <!-- Select -->
                <el-select
                  v-else-if="effectiveFieldType(field) === 'select'"
                  :model-value="getEntryValue(field)"
                  size="small"
                  filterable
                  allow-create
                  default-first-option
                  clearable
                  style="width: 100%"
                  placeholder="选择或输入"
                  @update:model-value="setEntryValue(field, $event)"
                >
                  <el-option v-for="opt in selectFieldOptions(field)" :key="opt.value" :label="opt.label" :value="opt.value" />
                </el-select>

                <!-- Multi-line Textarea (first-class support for P0-3!) -->
                <el-input
                  v-else-if="effectiveFieldType(field) === 'textarea'"
                  :model-value="getEntryValue(field)"
                  type="textarea"
                  :autosize="{ minRows: 3, maxRows: 8 }"
                  placeholder="支持换行与多段落输入"
                  @update:model-value="
                    (val) => {
                      setEntryValue(field, val)
                      $emit('schedule-history-refresh')
                    }
                  "
                />

                <!-- Standard Text Autocomplete -->
                <el-autocomplete
                  v-else
                  :model-value="getEntryValue(field)"
                  size="small"
                  style="width: 100%"
                  :placeholder="`输入${fillFieldLabel(field)}`"
                  :fetch-suggestions="(query, cb) => $emit('complete-field', field, query, cb)"
                  @input="
                    (val) => {
                      setEntryValue(field, val)
                      $emit('schedule-history-refresh')
                    }
                  "
                  @keyup.enter="$event.target.blur()"
                />

                <!-- Quick history/association chips -->
                <div v-if="templateStoredSuggestionItems(field).length" class="suggestion-row">
                  <el-tag
                    v-for="item in templateStoredSuggestionItems(field)"
                    :key="`${field.id}-${item.source}-${item.display}`"
                    size="small"
                    effect="plain"
                    :type="item.source === '关联' ? 'primary' : 'info'"
                    class="suggestion-tag"
                    @click.stop="$emit('apply-suggestion', field, item.value)"
                  >
                    {{ item.display }}
                    <span v-if="item.count">×{{ item.count }}</span>
                  </el-tag>
                </div>
              </div>
            </section>
          </div>

          <!-- Collapsible auto-synced follower / duplicate slots -->
          <el-collapse v-if="followerEntries.length" v-model="followersOpen" class="followers-collapse">
            <el-collapse-item :title="`自动同步的跟随位置（${followerEntries.length} 处，默认与主字段一致）`" name="followers">
              <div class="follower-grid">
                <div
                  v-for="field in followerEntries"
                  :key="`${field.id}#${field.posIndex ?? 0}`"
                  class="follower-card"
                >
                  <div class="follower-card-head">
                    <strong>{{ fillFieldLabel(field) }}</strong>
                    <span class="pos-badge">位置 {{ (field.posIndex ?? 0) + 1 }}</span>
                    <el-button
                      v-if="!field.isDuplicate"
                      size="small"
                      link
                      type="primary"
                      @click="$emit('set-field-type-override', field, field.type || 'text')"
                    >
                      改为独立填写
                    </el-button>
                  </div>
                  <div class="follower-value">{{ displayValue(getEntryValue(field)) || '（等待主字段填写）' }}</div>
                </div>
              </div>
            </el-collapse-item>
          </el-collapse>
        </div>

        <!-- Right: Live Bidirectional Document Preview -->
        <aside v-if="fillPreviewVisible" ref="previewWrapRef" class="fill-preview-panel">
          <div class="fill-preview-header">
            <strong>实时文档预览</strong>
            <span :class="{ 'preview-error-text': fillPreviewError }">
              {{ fillPreviewLoading ? '同步排版中…' : fillPreviewError || '点击高亮字段可定位左侧输入框' }}
            </span>
          </div>
          <div class="fill-preview-scroll">
            <DocumentPreview
              v-if="fillDocumentRuns.length"
              :runs="fillDocumentRuns"
              :overlays="fillPreviewOverlays"
              mode="fill"
              @click-overlay="handleOverlayClick"
            />
            <pre v-else-if="fillPreviewText" class="fill-preview-text">{{ fillPreviewText }}</pre>
            <div v-else class="fill-preview-status">
              <strong>{{ fillPreviewLoading ? '正在加载预览…' : '暂无可显示预览' }}</strong>
              <el-button v-if="!fillPreviewLoading" size="small" @click="$emit('reload-fill-preview')">重新加载</el-button>
            </div>
          </div>
        </aside>
      </div>
    </div>
  </section>
</template>

<script setup>
import { computed, nextTick, ref, watch } from 'vue'
import FileContinueMenu from '../../../shared/components/FileContinueMenu.vue'
import DocumentPreview from '@/shared/components/DocumentPreview.vue'
import TemplateLibrarySidebar from './TemplateLibrarySidebar.vue'
import {
  createPartyTempRowStore,
  displayValue,
  FIELD_TYPE_GROUPS,
  fieldFormKey,
  fieldIsMultiple,
  fieldSlotKey,
  fieldUsesRepeatablePrefix,
  fieldUsesRepeatableSuffix,
  filenamePreviewText,
  fillFieldLabel,
  isEmptyValue,
  optionalRulePrefix,
  optionalRuleSuffix,
  parseReferenceSourceKey,
  partySuffixOptions,
  referenceSelectionFor,
  referenceSourceKey,
  resolveReferenceValueFromSource,
  structureOverrideKey,
  typeActualOf,
  typeGroupOf,
  typeGroupSubOptions,
} from '../composables/fieldRowUtils.js'

const props = defineProps({
  templatePath: { type: String, default: '' },
  templateManifest: { type: Object, default: null },
  templateLibrary: { type: Array, default: () => [] },
  templateLibraryLoading: { type: Boolean, default: false },
  templateLibrarySearch: { type: String, default: '' },
  filenameTokens: { type: Array, default: () => [] },
  formValues: { type: Object, default: () => ({}) },
  referenceSelections: { type: Object, default: () => ({}) },
  structureOverrides: { type: Object, default: () => ({}) },
  typeOverrides: { type: Object, default: () => ({}) },
  activeFillFieldKey: { type: String, default: '' },
  historyContext: {
    type: Object,
    default: () => ({ lastValues: {}, fieldSuggestions: {}, semanticSuggestions: {}, associationSuggestions: {} }),
  },
  renderedOutputPath: { type: String, default: '' },
  rendering: { type: Boolean, default: false },
  batchProcessing: { type: Boolean, default: false },
  fieldSearch: { type: String, default: '' },
  onlyUnfilledRequired: { type: Boolean, default: false },
  unfilledRequiredCount: { type: Number, default: 0 },
  fillPreviewVisible: { type: Boolean, default: false },
  fillPreviewLoading: { type: Boolean, default: false },
  fillPreviewError: { type: String, default: '' },
  fillPreviewText: { type: String, default: '' },
  fillPreviewOverlays: { type: Array, default: () => [] },
  fillDocumentRuns: { type: Array, default: () => [] },
  renderableTemplateFields: { type: Array, default: () => [] },
  // Unfiltered entries for accurate progress calculation (F-08)
  allFillPositionEntries: { type: Array, default: () => [] },
  // Filtered entries displayed in the form
  fillPositionEntries: { type: Array, default: () => [] },
  filteredRenderableFields: { type: Array, default: () => [] },
})

const emit = defineEmits([
  'open-output',
  'open-output-dir',
  'load-template-library',
  'select-template-package',
  'open-template-from-library',
  'edit-template',
  'delete-template',
  'toggle-pin-template',
  'update:templateLibrarySearch',
  'update:fieldSearch',
  'update:onlyUnfilledRequired',
  'update:activeFillFieldKey',
  'apply-all-associations',
  'render-template',
  'reset-form',
  'batch-command',
  'schedule-history-refresh',
  'complete-field',
  'move-party-item',
  'remove-party-item',
  'add-party-item',
  'reference-selection-change',
  'apply-suggestion',
  'set-field-type-override',
  'update-form-value',
  'update-structure-override',
  'save-field-reference',
  'save-field-date-format',
  'toggle-fill-preview',
  'reload-fill-preview',
])

const libraryCollapsed = ref(false)
const followersOpen = ref([])
const formScrollRef = ref(null)
const previewWrapRef = ref(null)

const partyTempStore = createPartyTempRowStore((key, rows) => emit('update-form-value', key, rows))
const fieldTypeOverrideGroups = FIELD_TYPE_GROUPS.filter((g) => !['link', 'action'].includes(g.value))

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

function handleSelectLibraryItem(item) {
  emit('open-template-from-library', item)
}

function slotKeyFor(field) {
  return fieldSlotKey(field)
}

function hasSlotTypeOverride(field) {
  return Boolean(props.typeOverrides[slotKeyFor(field)])
}

function effectiveFieldType(field) {
  const slotKey = slotKeyFor(field)
  if (props.typeOverrides[slotKey]) return props.typeOverrides[slotKey]
  if (props.typeOverrides[field.id]) return props.typeOverrides[field.id]
  if ((field.posIndex ?? 0) > 0 && field.fillAllPositions) return 'reference'
  return field.type
}

function isFollowerEntry(field) {
  if (field.isDuplicate) return true
  if ((field.posIndex ?? 0) > 0 && field.fillAllPositions && !hasSlotTypeOverride(field)) return true
  return false
}

const primaryEntries = computed(() => props.fillPositionEntries.filter((f) => !isFollowerEntry(f)))
const followerEntries = computed(() => props.fillPositionEntries.filter((f) => isFollowerEntry(f)))

// F-08: Always compute progress against UNFILTERED entries!
const allEntries = computed(() =>
  props.allFillPositionEntries.length ? props.allFillPositionEntries : props.fillPositionEntries,
)
const editableEntries = computed(() => allEntries.value.filter((f) => f.editable && !f.isDuplicate))
const requiredEntries = computed(() => editableEntries.value.filter((f) => f.required))
const editableFieldCount = computed(() => editableEntries.value.length)
const requiredFieldCount = computed(() => requiredEntries.value.length)
const filledFieldCount = computed(
  () => editableEntries.value.filter((f) => !isEmptyValue(getEntryValue(f))).length,
)
const filledRequiredCount = computed(
  () => requiredEntries.value.filter((f) => !isEmptyValue(getEntryValue(f))).length,
)
const fillProgressPercent = computed(() =>
  editableFieldCount.value ? Math.round((filledFieldCount.value / editableFieldCount.value) * 100) : 0,
)

const filenamePreview = computed(() =>
  filenamePreviewText(props.filenameTokens, {
    formValues: props.formValues,
    fields: props.renderableTemplateFields,
    manifestName: props.templateManifest?.template?.name || props.templateManifest?.name || '',
  }),
)

const pendingAssociationCount = computed(() => {
  const assoc = props.historyContext?.associationSuggestions || {}
  let count = 0
  for (const field of props.renderableTemplateFields) {
    const key = fieldFormKey(field)
    if (!isEmptyValue(props.formValues[key])) continue
    const items = assoc[field.id] || assoc[field.name] || []
    if (items.length) count += 1
  }
  return count
})

function isWideField(field) {
  const type = effectiveFieldType(field)
  return fieldIsMultiple(field) || type === 'textarea' || type === 'checkbox_group' || type === 'radio_group'
}

function getEntryValue(field) {
  if (field.isDuplicate) {
    const primary = props.renderableTemplateFields.find((f) => f.name === field.name && !f._isDuplicate)
    return primary ? props.formValues[fieldFormKey(primary)] : props.formValues[fieldFormKey(field)]
  }
  const slotKey = slotKeyFor(field)
  if ((field.posIndex ?? 0) > 0) {
    const slotValue = props.formValues[slotKey]
    if (props.typeOverrides[slotKey] || slotValue !== undefined) return slotValue
  }
  return props.formValues[fieldFormKey(field)]
}

function setEntryValue(field, value) {
  if (field.isDuplicate) return
  const slotKey = slotKeyFor(field)
  emit('update-form-value', props.typeOverrides[slotKey] ? slotKey : fieldFormKey(field), value)
}

function toggleDateBlank(field) {
  setEntryValue(field, getEntryValue(field) === '留空' ? '' : '留空')
}

function onFieldTypeGroupChange(field, group) {
  emit('set-field-type-override', field, typeActualOf(group, null))
}

function getPartyListRows(field) {
  const key = fieldFormKey(field)
  return partyTempStore.rowsFor(key, props.formValues[key])
}

function commitPartyTempRow(field) {
  const key = fieldFormKey(field)
  partyTempStore.commit(key, props.formValues[key])
}

function getStructureOverride(field) {
  const key = structureOverrideKey(field)
  const stored = props.structureOverrides[key] || {}
  const rule = (field.markRefs || []).find((r) => r.optionalRule)?.optionalRule || field.optionalRule
  return {
    prefix: 'prefix' in stored ? stored.prefix : optionalRulePrefix(rule),
    suffix: 'suffix' in stored ? stored.suffix : optionalRuleSuffix(rule),
    itemSeparator: 'itemSeparator' in stored ? stored.itemSeparator : field.itemSeparator || '',
  }
}

function setStructureOverride(field, prop, value) {
  const key = structureOverrideKey(field)
  if (key) emit('update-structure-override', key, prop, value)
}

function hasOverallPrefix(field) {
  if (fieldIsMultiple(field) && fieldUsesRepeatablePrefix(field)) return false
  const rule = (field.markRefs || []).find((r) => r.optionalRule)?.optionalRule || field.optionalRule
  return Boolean(optionalRulePrefix(rule))
}

function hasOverallSuffix(field) {
  if (fieldIsMultiple(field) && fieldUsesRepeatableSuffix(field)) return false
  const rule = (field.markRefs || []).find((r) => r.optionalRule)?.optionalRule || field.optionalRule
  return Boolean(optionalRuleSuffix(rule))
}

function hasOverallStructure(field) {
  return hasOverallPrefix(field) || hasOverallSuffix(field)
}

function multiShowsPrefix(field) {
  return fieldUsesRepeatablePrefix(field)
}

function multiShowsSuffix(field) {
  return fieldUsesRepeatableSuffix(field)
}

function selectFieldOptions(field) {
  return (field.options || [])
    .map((opt) => ({ label: opt.label || '', value: opt.checkedText || opt.label || '' }))
    .filter((opt) => opt.label)
}

function isReferenceablePosition(field) {
  if (field.isReference) return true
  if (field.fillAllPositions && (field.posIndex ?? 0) > 0) return effectiveFieldType(field) === 'reference'
  return false
}

function getSavedReferenceKey(field) {
  return referenceSelectionFor(props.referenceSelections, field)
}

function getReferenceSelection(field) {
  return referenceSelectionFor(props.referenceSelections, field)
}

function followerReferenceLabel(field) {
  const savedKey = getSavedReferenceKey(field)
  if (savedKey) {
    const parsed = parseReferenceSourceKey(savedKey)
    if (parsed.sourceField) return `引用：${parsed.sourceField}`
  }
  if (field.reference?.sourceField) return `引用：${field.reference.sourceField}`
  return '选择要引用的字段'
}

function referenceFillOptions(field) {
  const options = []
  const seen = new Set()
  for (const cand of props.renderableTemplateFields) {
    if (cand.id === field.id || cand.type === 'reference' || cand._isDuplicate) continue
    if (seen.has(cand.name)) continue
    seen.add(cand.name)
    options.push({
      key: referenceSourceKey('field', cand.name, null),
      label: cand.label || cand.name,
    })
  }
  return options
}

function referenceResolvedPreview(field) {
  const key = getReferenceSelection(field)
  const source = key
    ? parseReferenceSourceKey(key)
    : field.reference
      ? {
          mode: field.reference.sourceMode || 'field',
          sourceField: field.reference.sourceField || '',
          sourceSemanticKey: field.reference.sourceSemanticKey || '',
          sourceIndex: field.reference.sourceIndex ?? null,
        }
      : null
  if (!source) return ''
  const lookup = {}
  for (const f of props.renderableTemplateFields) {
    const v = props.formValues[fieldFormKey(f)]
    lookup[f.id] = v
    if (!(f.name in lookup)) lookup[f.name] = v
    if (f.semanticKey && !(f.semanticKey in lookup)) lookup[f.semanticKey] = v
  }
  return resolveReferenceValueFromSource(source, lookup)
}

function templateStoredSuggestionItems(field) {
  const assoc = props.historyContext?.associationSuggestions?.[field.id] || props.historyContext?.associationSuggestions?.[field.name] || []
  const local = props.historyContext?.fieldSuggestions?.[field.id] || props.historyContext?.fieldSuggestions?.[field.name] || []
  const seen = new Set()
  const out = []
  for (const item of [...assoc, ...local]) {
    const text = String(item?.display || '').trim()
    if (!text || seen.has(text)) continue
    seen.add(text)
    out.push(item)
    if (out.length >= 4) break
  }
  return out
}

// Bidirectional preview <-> form navigation
async function handleOverlayClick(overlay) {
  if (!overlay?.fieldKey) return
  emit('update:activeFillFieldKey', overlay.fieldKey)
  await nextTick()
  const escaped = window.CSS?.escape ? window.CSS.escape(overlay.fieldKey) : String(overlay.fieldKey).replace(/"/g, '\\"')
  const card = formScrollRef.value?.querySelector(`[data-field-card-key="${escaped}"]`)
  card?.scrollIntoView?.({ block: 'center', behavior: 'smooth' })
  const input = card?.querySelector('input, textarea')
  input?.focus?.()
}

watch(
  () => props.activeFillFieldKey,
  async (key) => {
    if (!key || !props.fillPreviewVisible) return
    await nextTick()
    const escaped = window.CSS?.escape ? window.CSS.escape(key) : String(key).replace(/"/g, '\\"')
    const el = previewWrapRef.value?.querySelector(`[data-field-key="${escaped}"]`)
    el?.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' })
  },
)
</script>

<style scoped>
.render-workspace {
  display: flex;
  gap: 12px;
  height: 100%;
  min-height: 0;
  padding-top: 6px;
}

.fill-main-shell {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  border: 1px solid var(--docsy-border-subtle);
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-elevated);
  overflow: hidden;
}

.fill-command-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.active-template-heading {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.heading-title-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.active-template-label {
  padding: 1px 7px;
  border-radius: 999px;
  background: color-mix(in srgb, var(--docsy-primary) 12%, transparent);
  color: var(--docsy-primary);
  font-size: 11px;
  font-weight: 600;
}

.active-template-heading h3 {
  margin: 0;
  font-size: 15px;
  color: var(--docsy-text-strong);
}

.active-template-heading p {
  margin: 0;
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.filename-inline strong {
  color: var(--docsy-text-strong);
}

.fill-command-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.fill-command-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

.field-search-input {
  width: 150px;
}

.fill-progress-track {
  height: 3px;
  background: var(--docsy-border-subtle);
}

.fill-progress-track span {
  display: block;
  height: 100%;
  background: var(--docsy-primary);
  transition: width 0.2s ease;
}

.assoc-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 14px;
  background: color-mix(in srgb, var(--docsy-primary) 8%, var(--docsy-surface-elevated));
  border-bottom: 1px solid color-mix(in srgb, var(--docsy-primary) 22%, transparent);
  font-size: 12.5px;
  color: var(--docsy-text-strong);
}

.fill-workbench {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 1fr;
}

.fill-workbench.with-preview {
  grid-template-columns: minmax(420px, 55%) minmax(320px, 45%);
}

.field-editor-column {
  min-height: 0;
  overflow-y: auto;
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.template-form-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 10px;
}

.fill-field-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-elevated);
  transition: border-color 0.14s, box-shadow 0.14s;
}

.fill-field-card.is-wide {
  grid-column: 1 / -1;
}

.fill-field-card.is-filled {
  border-color: color-mix(in srgb, var(--docsy-success) 38%, var(--docsy-border-subtle));
}

.fill-field-card.is-active {
  border-color: var(--docsy-primary);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--docsy-primary) 14%, transparent);
}

.fill-field-header {
  display: flex;
  align-items: center;
  gap: 6px;
}

.field-name {
  font-size: 13px;
  color: var(--docsy-text-strong);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.required-dot {
  font-style: normal;
  font-size: 10px;
  padding: 1px 5px;
  border-radius: 4px;
  background: color-mix(in srgb, var(--docsy-danger) 12%, transparent);
  color: var(--docsy-danger);
}

.override-badge,
.pos-badge {
  font-size: 10px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--docsy-surface-subtle);
  color: var(--docsy-text-muted);
}

.field-more-button {
  margin-left: auto;
  border: 1px solid transparent;
  background: transparent;
  border-radius: 4px;
  padding: 0 6px;
  color: var(--docsy-text-muted);
  cursor: pointer;
}

.field-more-button:hover {
  border-color: var(--docsy-border-subtle);
  color: var(--docsy-text-strong);
}

.fill-field-body {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.fill-structure-inline,
.date-fill-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.date-blank-text {
  flex: 1;
  font-size: 12px;
  color: var(--docsy-text-muted);
  padding: 4px 8px;
  border-radius: 4px;
  background: var(--docsy-surface-subtle);
}

.party-list-editor {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.party-list-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.party-order {
  width: 20px;
  text-align: center;
  font-size: 11px;
  color: var(--docsy-text-muted);
}

.party-affix-input {
  width: 110px;
}

.party-main-input {
  flex: 1;
  min-width: 120px;
}

.party-row-actions {
  display: inline-flex;
  gap: 2px;
}

.party-row-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

.party-list-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-top: 2px;
}

.party-sep-hint {
  font-size: 11.5px;
  color: var(--docsy-text-muted);
}

.reference-live-preview {
  font-size: 11.5px;
  color: var(--docsy-primary);
}

.suggestion-row {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.suggestion-tag {
  cursor: pointer;
}

.followers-collapse {
  border-radius: var(--docsy-radius);
  border: 1px solid var(--docsy-border-subtle);
  padding: 0 12px;
}

.follower-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 8px;
}

.follower-card {
  padding: 8px 10px;
  border-radius: var(--docsy-radius);
  border: 1px dashed var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
}

.follower-card-head {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
}

.follower-value {
  margin-top: 4px;
  font-size: 12px;
  color: var(--docsy-text-muted);
}

.fill-preview-panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
  border-left: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-canvas);
}

.fill-preview-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--docsy-border-subtle);
  background: var(--docsy-surface-subtle);
  font-size: 12px;
}

.fill-preview-header strong {
  color: var(--docsy-text-strong);
}

.fill-preview-header span {
  color: var(--docsy-text-muted);
}

.preview-error-text {
  color: var(--docsy-danger) !important;
}

.fill-preview-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 12px;
}

.fill-preview-scroll :deep(.document-preview) {
  max-height: none;
}

.fill-preview-text {
  margin: 0;
  padding: 16px;
  white-space: pre-wrap;
  background: var(--docsy-preview-paper);
  border-radius: var(--docsy-radius);
  font-size: 13px;
  line-height: 1.8;
}

.fill-preview-status {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 40px 16px;
  color: var(--docsy-text-muted);
}

.fill-structure-editor {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.setting-group {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 8px 10px;
  border-radius: var(--docsy-radius);
  background: var(--docsy-surface-subtle);
}

.setting-badge {
  align-self: flex-start;
  padding: 1px 6px;
  border-radius: 4px;
  font-size: 10.5px;
  font-weight: 600;
}

.setting-badge.is-session {
  background: color-mix(in srgb, var(--docsy-warning) 16%, transparent);
  color: var(--docsy-warning);
}

.setting-badge.is-persist {
  background: color-mix(in srgb, var(--docsy-primary) 14%, transparent);
  color: var(--docsy-primary);
}

.setting-row {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.setting-label {
  font-size: 11.5px;
  color: var(--docsy-text-muted);
}

.type-override-pair {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6px;
}
</style>
