// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

// Writes the translations accepted on shlf.bid/translate into src/texts/.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';

const ACCEPTED = 'https://shlf.bid/translations/site/accepted';
const LANGUAGE = /^[a-z]{2,3}(-[A-Z]{2})?$/;
const FORM = /#(zero|one|two|few|many)$/;

const fileOf = (language) => new URL(`../../src/texts/${language}.json`, import.meta.url);
const read = (language) => JSON.parse(readFileSync(fileOf(language), 'utf8'));
const english = read('en');
const isInUse = (key) =>
  Object.hasOwn(english, key) || (FORM.test(key) && Object.hasOwn(english, key.replace(FORM, '#other')));

const response = await fetch(process.argv[2] ?? ACCEPTED);
if (!response.ok) throw new Error(`${ACCEPTED} answers ${response.status}`);

for (const [language, accepted] of Object.entries(await response.json())) {
  if (!LANGUAGE.test(language) || language === 'en') continue;
  const known = existsSync(fileOf(language)) ? read(language) : {};
  const added = Object.entries(accepted).filter(([key]) => isInUse(key));
  if (!added.length) continue;
  const texts = Object.entries({ ...known, ...Object.fromEntries(added) });
  const sorted = Object.fromEntries(texts.sort(([one], [other]) => (one < other ? -1 : 1)));
  writeFileSync(fileOf(language), `${JSON.stringify(sorted, null, 2)}\n`);
  console.log(`${language}: ${added.length} texts`);
}
