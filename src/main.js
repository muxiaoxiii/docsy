import { createApp } from 'vue'
import { createPinia } from 'pinia'
import ElementPlus from 'element-plus'
import 'element-plus/dist/index.css'
import zhCn from 'element-plus/dist/locale/zh-cn.mjs'

import App from './App.vue'
import router from './router'
import './styles.css'
import './shared/motion.css'
import './shared/controls.css'
import { dialogTransition, installUiMotion } from './shared/motion/uiMotion.js'
import { logError } from './services/appLogger.js'

const app = createApp(App)

app.config.errorHandler = (err, _instance, info) => {
  void logError('vue.error', `Unhandled Vue error (${info || 'unknown'})`, { error: err })
  console.error(err)
}

window.addEventListener('unhandledrejection', (event) => {
  void logError('window.rejection', 'Unhandled promise rejection', { error: event.reason })
})

app.use(createPinia())
app.use(router)
app.use(ElementPlus, { locale: zhCn, dialog: { transition: dialogTransition } })
installUiMotion(app)

// 禁用非编辑区默认右键上下文菜单，保留输入框/可编辑区的复制粘贴等原生右键行为
document.addEventListener('contextmenu', (e) => {
  const target = e.target
  if (
    target instanceof globalThis.Element &&
    target.closest('input, textarea, [contenteditable="true"], [contenteditable=""]')
  ) {
    return
  }
  e.preventDefault()
})

app.mount('#app')
