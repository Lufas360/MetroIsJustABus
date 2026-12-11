import { expect, passenger, signIn, test } from './fixtures'

test('reaches the schedules by keyboard without horizontal scrolling on a narrow screen', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/journeys')
  const target = page.getByRole('navigation', { name: 'Navegação principal' }).getByRole('link', { name: 'Horários' })
  for (let index = 0; index < 12; index++) {
    await page.keyboard.press('Tab')
    if (await target.evaluate(link => link === document.activeElement)) break
  }
  await expect(target).toBeFocused()
  expect(await target.evaluate(link => link.matches(':focus-visible'))).toBe(true)
  expect(await target.evaluate(link => getComputedStyle(link).outlineStyle)).toBe('solid')
  let offline = true
  await page.route(/\/api\/v1\/lines$/, route => offline ? route.abort('internetdisconnected') : route.continue())
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/\/network$/)
  const lines = page.getByRole('region', { name: 'Linhas', exact: true })
  await expect(lines.getByRole('alert')).toBeVisible()
  offline = false
  await lines.getByRole('button', { name: 'Tentar novamente' }).click()
  await expect(lines.getByRole('listitem').first()).toBeVisible()
  await expect(page.getByRole('navigation', { name: 'Navegação principal' })).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390)
})

test('keeps passenger entry pages labelled and within a narrow viewport', async ({ page, request }) => {
  const account = await passenger(request)
  await page.goto('/login')
  await signIn(page, account)
  await expect.poll(() => page.evaluate(() => sessionStorage.getItem('metro.passenger.session.v1') !== null))
    .toBe(true)
  const screens = [
    { path: '/map', heading: 'Rede Metrobus' },
    { path: '/journeys', heading: 'Planear viagem' },
    { path: '/wallet', heading: 'Os meus bilhetes' },
    { path: '/notifications', heading: 'Notificações' },
  ]
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 })
    for (const screen of screens) {
      await page.goto(screen.path)
      const navigation = page.getByRole('navigation', { name: 'Navegação principal' })
      await expect(navigation).toBeVisible()
      await expect(page.getByRole('heading', { name: screen.heading })).toBeVisible()
      const skipLink = page.getByRole('link', { name: 'Saltar para o conteúdo' })
      await page.keyboard.press('Tab')
      await expect(skipLink).toBeFocused()
      await expect(skipLink).toBeVisible()
      const schedulesLink = navigation.getByRole('link', { name: 'Horários' })
      for (let index = 0; index < 12; index++) {
        await page.keyboard.press('Tab')
        if (await schedulesLink.evaluate(link => link === document.activeElement)) break
      }
      await expect(schedulesLink).toBeFocused()
      expect(await schedulesLink.evaluate(link => link.matches(':focus-visible'))).toBe(true)
      const focusStyle = await schedulesLink.evaluate(link => {
        const style = getComputedStyle(link)
        return { outlineStyle: style.outlineStyle, outlineWidth: style.outlineWidth,
          outlineColor: style.outlineColor, boxShadow: style.boxShadow }
      })
      expect(focusStyle.outlineStyle, `${screen.path} visible keyboard indicator ${JSON.stringify(focusStyle)}`)
        .toBe('solid')
      const unnamedControls = await page.locator(
        'a, button, input:not([type="hidden"]), select, textarea, [role="button"]',
      ).evaluateAll(elements => elements.filter(element => {
        const node = element as HTMLElement
        const input = element as HTMLInputElement
        return !(node.getAttribute('aria-label')?.trim()
          || node.getAttribute('aria-labelledby')?.trim()
          || node.getAttribute('title')?.trim()
          || node.textContent?.trim()
          || input.labels?.length)
      }).map(element => element.outerHTML.slice(0, 120)))
      expect(unnamedControls, `${screen.path} controls have accessible names`).toEqual([])
      const contrastFailures = await page.locator('main a, main label, main button:not(:disabled)')
        .evaluateAll(elements => {
          const channels = (value: string) => {
            const match = value.match(/rgba?\(([^)]+)\)/)
            if (!match) return null
            const [red, green, blue, alpha = 1] = match[1].split(',').map(part => Number.parseFloat(part))
            return { red, green, blue, alpha }
          }
          const luminance = ({ red, green, blue }: { red: number; green: number; blue: number }) => {
            const linear = [red, green, blue].map(channel => {
              const value = channel / 255
              return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4
            })
            return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
          }
          return elements.flatMap(element => {
            let node: HTMLElement | null = element as HTMLElement
            let background = { red: 255, green: 255, blue: 255, alpha: 1 }
            while (node) {
              const style = getComputedStyle(node)
              if (style.backgroundImage !== 'none') return []
              const color = channels(style.backgroundColor)
              if (color && color.alpha > 0) {
                background = color.alpha < 1 ? {
                  red: color.red * color.alpha + background.red * (1 - color.alpha),
                  green: color.green * color.alpha + background.green * (1 - color.alpha),
                  blue: color.blue * color.alpha + background.blue * (1 - color.alpha), alpha: 1,
                } : color
                if (color.alpha === 1) break
              }
              node = node.parentElement
            }
            const foreground = channels(getComputedStyle(element).color)
            if (!foreground) return []
            const size = Number.parseFloat(getComputedStyle(element).fontSize)
            const bold = Number.parseInt(getComputedStyle(element).fontWeight) >= 700
            const minimum = size >= 24 || (size >= 18.66 && bold) ? 3 : 4.5
            const ratio = (Math.max(luminance(foreground), luminance(background)) + 0.05)
              / (Math.min(luminance(foreground), luminance(background)) + 0.05)
            return ratio < minimum ? [{ text: element.textContent?.trim().slice(0, 60), ratio, minimum }] : []
          })
        })
      expect(contrastFailures, `${screen.path} key text meets WCAG contrast`).toEqual([])
      if (width === 390) {
        expect(await page.evaluate(() => document.documentElement.scrollWidth))
          .toBeLessThanOrEqual(width)
      }
    }
  }
})
