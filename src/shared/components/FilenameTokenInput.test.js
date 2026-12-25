// @vitest-environment jsdom
import { createApp, h, nextTick, ref } from 'vue'
import { afterEach, describe, expect, it } from 'vitest'
import FilenameTokenInput from './FilenameTokenInput.vue'

let currentApp = null
let currentHost = null

afterEach(() => {
  if (currentApp) {
    currentApp.unmount()
    currentApp = null
  }
  if (currentHost) {
    currentHost.remove()
    currentHost = null
  }
})

const passthrough = (_, { slots }) => h('div', [slots.default?.(), slots.dropdown?.()])

function mountTokenInput(initialTokens = []) {
  const model = ref(initialTokens)
  const emitted = []
  currentHost = document.createElement('div')
  document.body.appendChild(currentHost)
  currentApp = createApp(() =>
    h(FilenameTokenInput, {
      modelValue: model.value,
      availableFields: [
        { name: '原告', label: '原告名称' },
        { name: '案号', label: '案号' },
      ],
      sampleValues: {
        原告: [{ prefix: '原告', name: '甲公司', suffix: '（一审）' }],
        案号: '（2026）京73行初6506号',
      },
      templateName: '送达地址确认书',
      'onUpdate:modelValue': (val) => {
        model.value = val
        emitted.push(val)
      },
    }),
  )
  currentApp.component('ElDropdown', passthrough)
  currentApp.component('ElDropdownMenu', passthrough)
  currentApp.component('ElDropdownItem', passthrough)
  currentApp.mount(currentHost)
  return { host: currentHost, model, emitted }
}

describe('FilenameTokenInput', () => {
  it('F-06: 输入文本后直接点击预设按钮，不丢失刚输入的字面量', async () => {
    const { host, emitted } = mountTokenInput()
    const input = host.querySelector('.fn-input')
    input.dispatchEvent(new window.FocusEvent('focus'))
    input.value = '民事起诉状-'
    input.dispatchEvent(new window.Event('input'))
    await nextTick()

    host.querySelector('.fn-btn-template').click()
    await nextTick()

    expect(emitted.length).toBeGreaterThan(0)
    const latest = emitted[emitted.length - 1]
    expect(latest.map((t) => `${t.type}:${t.value}`)).toEqual(['literal:民事起诉状-', 'preset:模板名'])
  })

  it('F-06: 输入 [[ 并继续键入筛选字时自动补全保持打开并过滤字段', async () => {
    const { host } = mountTokenInput()
    const input = host.querySelector('.fn-input')
    input.dispatchEvent(new window.FocusEvent('focus'))
    input.value = '[[原'
    input.setSelectionRange(3, 3)
    input.dispatchEvent(new window.Event('input'))
    await nextTick()

    const items = Array.from(host.querySelectorAll('.fn-ac-item')).map((n) => n.textContent.trim())
    expect(items).toEqual(['原告名称'])
  })

  it('previewToken 正确格式化当事人对象含前后缀', () => {
    const { host } = mountTokenInput([
      { id: '1', type: 'preset', value: '模板名' },
      { id: '2', type: 'literal', value: '-' },
      { id: '3', type: 'field', value: '原告' },
    ])
    const blocks = Array.from(host.querySelectorAll('.fn-block')).map((n) => n.textContent.trim())
    expect(blocks).toEqual(['送达地址确认书', '-', '原告甲公司（一审）'])
  })
})
