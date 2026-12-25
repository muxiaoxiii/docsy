import { Document, DocumentChecked, Files, Picture, VideoCamera } from '@element-plus/icons-vue'

const modules = import.meta.glob('../modules/*/index.js', { eager: true })

const moduleIcons = {
  Document,
  DocumentChecked,
  Files,
  Picture,
  VideoCamera,
}

export const moduleRegistry = Object.values(modules)
  .map((m) => m.default)
  .filter(Boolean)
  .sort((a, b) => (a.order ?? 1000) - (b.order ?? 1000))

export function getRoutes() {
  return moduleRegistry.flatMap((m) => m.routes || [])
}

export function getMenuItems(settings = {}) {
  return orderedModules(settings)
    .filter((m) => m.menuItems)
    .flatMap((m) =>
      m.menuItems.map((item) => ({
        ...item,
        icon: resolveModuleIcon(item.icon || m.icon),
        moduleId: m.id,
      })),
    )
    .filter((item) => isModuleVisible(item.moduleId, settings) && isModuleVisible(item.route, settings))
}

export function getHomeCards(settings = {}) {
  return orderedModules(settings)
    .filter((m) => isModuleVisible(m.id, settings))
    .flatMap((m) =>
      (m.homeCards || []).map((card) => ({
        ...card,
        icon: resolveModuleIcon(card.icon || m.icon),
        moduleId: m.id,
      })),
    )
}

export function getMenuModules() {
  return moduleRegistry
    .filter((m) => m.menuItems?.length)
    .map((m) => ({
      id: m.id,
      name: m.name,
      icon: resolveModuleIcon(m.icon),
      defaultVisible: m.defaultVisible !== false,
    }))
}

export function defaultMenuOrder() {
  return getMenuModules().map((m) => m.id)
}

function orderedModules(settings = {}) {
  const configuredOrder = Array.isArray(settings.menu_order) ? settings.menu_order : []
  const knownIds = new Set(moduleRegistry.map((module) => module.id))
  const order = configuredOrder.filter((id) => knownIds.has(id))
  for (const module of moduleRegistry) {
    if (order.includes(module.id)) continue
    const insertAt = order.findIndex((id) => {
      const existing = moduleRegistry.find((candidate) => candidate.id === id)
      return (existing?.order ?? 1000) > (module.order ?? 1000)
    })
    if (insertAt === -1) order.push(module.id)
    else order.splice(insertAt, 0, module.id)
  }
  const orderIndex = new Map(order.map((id, index) => [id, index]))
  return [...moduleRegistry].sort((a, b) => {
    const aRank = orderIndex.has(a.id) ? orderIndex.get(a.id) : Number.MAX_SAFE_INTEGER
    const bRank = orderIndex.has(b.id) ? orderIndex.get(b.id) : Number.MAX_SAFE_INTEGER
    if (aRank !== bRank) return aRank - bRank
    return (a.order ?? 1000) - (b.order ?? 1000)
  })
}

function isModuleVisible(id, settings = {}) {
  const visibility = settings.menu_visibility || {}
  if (Object.prototype.hasOwnProperty.call(visibility, id)) {
    return visibility[id] !== false
  }
  const mod = moduleRegistry.find((m) => m.id === id)
  return mod ? mod.defaultVisible !== false : true
}

function resolveModuleIcon(icon) {
  if (typeof icon !== 'string') return icon
  return moduleIcons[icon]
}
