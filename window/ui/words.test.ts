import { expect, test } from 'vitest'
import { en, refused, ru, words } from './words'

test('в обоих словарях одни и те же ключи', () => {
  expect(Object.keys(en).sort()).toEqual(Object.keys(ru).sort())
})

test('не русский язык системы — английский', () => {
  expect([words('ru-UZ'), words('ru'), words('en-US'), words('uz-UZ'), words('')]).toEqual([ru, ru, en, en, en])
})

test('отказ программы говорится на языке страницы, а чужая ошибка — как есть', () => {
  const told = { why: 'already_told', issue: 'a' }
  expect([refused(ru, told), refused(en, told)]).toEqual(['a: ответ уже передан', 'a: the answer is already passed'])
  expect(refused(en, { why: 'not_led', command: 'bdvr resume' })).toContain('bdvr resume')
  expect(refused(en, { why: 'empty_answer' })).toBe('an empty answer is not sent')
  expect(refused(en, { why: 'other', text: 'board is locked' })).toBe('board is locked')
  expect(refused(ru, 'обрыв')).toBe('обрыв')
})
