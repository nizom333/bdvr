import { expect, test } from 'vitest'
import { en, ru, words } from './words'

test('в обоих словарях одни и те же ключи', () => {
  expect(Object.keys(en).sort()).toEqual(Object.keys(ru).sort())
})

test('не русский язык системы — английский', () => {
  expect([words('ru-UZ'), words('ru'), words('en-US'), words('uz-UZ'), words('')]).toEqual([ru, ru, en, en, en])
})
