import { expect, test } from 'vitest'
import { amount, excerpts, grouped, reportName, taskName } from './words'

test('numbers keep every digit', () => {
  expect(grouped('-12345678901234567890.05')).toBe('−12,345,678,901,234,567,890.05')
  expect(amount('12.3', '%')).toBe('12.3%')
  expect(amount('1.59', 'times')).toBe('1.59')
  expect(amount(null, 'SEK')).toBe('No answer')
  expect(amount('0', 'SEK')).toBe('0 SEK')
})

test('excerpts merge neighbours and stay inside the report', () => {
  expect(excerpts([50, 3, 9, 50, 0, 99], 52)).toEqual([
    [1, 13],
    [46, 52],
  ])
  expect(excerpts([], 10)).toEqual([])
})

test('names are readable', () => {
  expect(reportName('SE-5590000000-2025-12-31')).toBe('559000-0000, year to 2025-12-31')
  expect(taskName('net_margin')).toBe('Net margin')
})
