import { describe, it, expect } from 'vitest'
import {
  defaultMenuOrder,
  getHomeCards,
  getMenuItems,
  getMenuModules,
  getRoutes,
  moduleRegistry,
} from './moduleRegistry.js'

describe('Module Registry', () => {
  it('discovers real application modules sorted by order with unique ids', () => {
    expect(moduleRegistry.length).toBeGreaterThanOrEqual(6)
    const ids = moduleRegistry.map((m) => m.id)
    expect(new Set(ids).size).toBe(ids.length)
    expect(ids).toContain('pdf-tools')
    expect(ids).toContain('evidence-pdf')
    expect(ids).toContain('markdown-convert')

    for (let i = 1; i < moduleRegistry.length; i++) {
      expect(moduleRegistry[i - 1].order ?? 1000).toBeLessThanOrEqual(moduleRegistry[i].order ?? 1000)
    }
  })

  it('exposes routes for registered modules', () => {
    const routes = getRoutes()
    expect(routes.length).toBeGreaterThan(0)
    for (const route of routes) {
      expect(route.path).toBeTruthy()
      expect(route.name || route.redirect).toBeTruthy()
    }
  })

  it('orders and filters menu items according to settings', () => {
    const defaultOrder = defaultMenuOrder()
    expect(defaultOrder).toEqual(getMenuModules().map((m) => m.id))
    expect(defaultOrder.length).toBeGreaterThan(2)

    const reversedOrder = [...defaultOrder].reverse()
    const orderedItems = getMenuItems({ menu_order: reversedOrder })
    const firstOrderedModule = orderedItems[0]?.moduleId
    expect(firstOrderedModule).toBe(reversedOrder[0])

    const hiddenId = defaultOrder[0]
    const visibleItems = getMenuItems({ menu_visibility: { [hiddenId]: false } })
    expect(visibleItems.some((item) => item.moduleId === hiddenId)).toBe(false)
    expect(visibleItems.length).toBeLessThan(getMenuItems().length)
  })

  it('filters home cards by module visibility and resolves icons', () => {
    const allCards = getHomeCards()
    expect(allCards.length).toBeGreaterThan(0)
    const targetModuleId = allCards[0].moduleId
    expect(allCards[0].icon).toBeDefined()

    const filteredCards = getHomeCards({ menu_visibility: { [targetModuleId]: false } })
    expect(filteredCards.some((card) => card.moduleId === targetModuleId)).toBe(false)
  })
})
