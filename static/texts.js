// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

const root = document.documentElement;
const open = document.querySelector('[data-languages]')?.dataset.languages.split(' ');
const spoken = navigator.languages.map((tag) => tag.split('-')[0].replace(/^n[bn]$/, 'no'));
const wanted = open ? spoken.find((code) => code === 'en' || open.includes(code)) : root.lang;

/** The language of the page, or of the visitor where the address has none. */
export const language = wanted ?? 'en';

const load = async () => {
  if (language === 'en') return {};
  const response = await fetch(root.dataset.texts + language).catch(() => undefined);
  return response?.ok ? response.json() : {};
};

/** Translations by their English text. */
export const texts = await load();

/** The text with its `%s`, or `%1$s` and `%2$s`, filled in. */
export const say = (text, ...values) =>
  (texts[text] ?? text).replace(/%(?:(\d)\$)?s/g, (_, place = 1) => values[place - 1]);
